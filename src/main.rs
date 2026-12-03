use async_signal::{Signal, Signals};
use futures_lite::StreamExt;
use gtk::{gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, Layer, LayerShell};
use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use zbus::zvariant::OwnedValue;

enum Update {
    Show(u32, String, String, String),
    Close(u32),
}

struct Notifications {
    updates: async_channel::Sender<Update>,
    next_id: AtomicU32,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        _app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        _actions: Vec<String>,
        _hints: HashMap<String, OwnedValue>,
        _expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id == 0 {
            self.next_id.fetch_add(1, Ordering::Relaxed)
        } else {
            replaces_id
        };
        let _ = self
            .updates
            .send(Update::Show(
                id,
                app_icon.into(),
                summary.into(),
                body.into(),
            ))
            .await;
        id
    }

    async fn close_notification(&self, id: u32) {
        let _ = self.updates.send(Update::Close(id)).await;
    }

    fn get_capabilities(&self) -> Vec<&str> {
        vec!["body"]
    }

    fn get_server_information(&self) -> (&str, &str, &str, &str) {
        ("mako-rs", "mako-rs", env!("CARGO_PKG_VERSION"), "1.2")
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;
}

struct Card {
    id: u32,
    widget: gtk::Button,
    timer: Option<glib::SourceId>,
}

#[derive(Default)]
struct Cards(Vec<Card>);

fn remove_card(cards: &RefCell<Cards>, stack: &gtk::Box, id: u32) -> bool {
    let mut cards = cards.borrow_mut();
    let Some(index) = cards.0.iter().position(|card| card.id == id) else {
        return false;
    };
    let card = cards.0.remove(index);
    if let Some(timer) = card.timer {
        timer.remove();
    }
    stack.remove(&card.widget);
    true
}

fn label(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_max_width_chars(38);
    label
}

fn load_theme(provider: &gtk::CssProvider, path: &std::path::Path) {
    let config = std::fs::read_to_string(path).unwrap_or_default();
    let color = |key, fallback| {
        config
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once('=')?;
                let value = value.trim();
                let hex = value.strip_prefix('#')?;
                (name == key
                    && matches!(hex.len(), 6 | 8)
                    && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
                .then_some(value)
            })
            .unwrap_or(fallback)
            .to_owned()
    };
    provider.load_from_data(&format!(
        "window {{ background: transparent; }}
         button.notification {{ background: {}; color: {}; border: 2px solid {};
           border-radius: 12px; padding: 14px; min-width: 348px;
           font: 11pt 'Adwaita Sans'; }}
         .summary {{ font-weight: bold; }}",
        color("background-color", "#1C1E21F2"),
        color("text-color", "#E3E4E1"),
        color("border-color", "#A6B1BF")
    ));
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    gtk::init()?;
    let mut reloads = Signals::new([Signal::Hup])?;
    let (sender, receiver) = async_channel::unbounded();
    let connection = zbus::blocking::connection::Builder::session()?
        .name("org.freedesktop.Notifications")?
        .serve_at(
            "/org/freedesktop/Notifications",
            Notifications {
                updates: sender,
                next_id: AtomicU32::new(1),
            },
        )?
        .build()?;
    let provider = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().ok_or("no display")?,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let theme =
        PathBuf::from(std::env::var("HOME")?).join(".config/theme-switcher/current/mako.conf");
    load_theme(&provider, &theme);
    glib::MainContext::default().spawn_local(async move {
        while let Some(Ok(_)) = reloads.next().await {
            load_theme(&provider, &theme);
        }
    });

    let window = gtk::Window::new();
    window.init_layer_shell();
    window.set_namespace(Some("mako-rs"));
    window.set_layer(Layer::Top);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Right, true);
    window.set_margin(Edge::Top, 12);
    window.set_margin(Edge::Right, 12);
    let stack = gtk::Box::new(gtk::Orientation::Vertical, 6);
    window.set_child(Some(&stack));
    let cards = Rc::new(RefCell::new(Cards::default()));
    let interface = connection
        .object_server()
        .interface::<_, Notifications>("/org/freedesktop/Notifications")?;
    let emitter = interface.signal_emitter().clone();
    let dismiss = Rc::new({
        let (cards, stack, window) = (cards.clone(), stack.clone(), window.clone());
        move |id, reason| {
            if remove_card(&cards, &stack, id) {
                window.set_visible(!cards.borrow().0.is_empty());
                let emitter = emitter.clone();
                glib::MainContext::default().spawn_local(async move {
                    let _ = Notifications::notification_closed(&emitter, id, reason).await;
                });
            }
        }
    });
    glib::MainContext::default().spawn_local(async move {
        while let Ok(update) = receiver.recv().await {
            let Update::Show(id, icon, summary, body) = update else {
                if let Update::Close(id) = update {
                    dismiss(id, 3);
                }
                continue;
            };
            remove_card(&cards, &stack, id);
            let overflow = cards.borrow().0.get(3).map(|card| card.id);
            if let Some(oldest) = overflow {
                dismiss(oldest, 4);
            }
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            if !icon.is_empty() {
                let image = if icon.starts_with('/') {
                    gtk::Image::from_file(icon)
                } else {
                    gtk::Image::from_icon_name(&icon)
                };
                image.set_pixel_size(36);
                row.append(&image);
            }
            let text = gtk::Box::new(gtk::Orientation::Vertical, 4);
            let title = label(&summary);
            title.add_css_class("summary");
            text.append(&title);
            if !body.is_empty() {
                text.append(&label(&body));
            }
            row.append(&text);
            let widget = gtk::Button::builder()
                .child(&row)
                .css_classes(["notification"])
                .build();
            widget.connect_clicked({
                let dismiss = dismiss.clone();
                move |_| dismiss(id, 2)
            });
            let timer = glib::timeout_add_local_once(Duration::from_secs(4), {
                let cards = cards.clone();
                let dismiss = dismiss.clone();
                move || {
                    if let Some(card) = cards.borrow_mut().0.iter_mut().find(|card| card.id == id) {
                        card.timer.take();
                    }
                    dismiss(id, 1);
                }
            });
            stack.prepend(&widget);
            cards.borrow_mut().0.insert(
                0,
                Card {
                    id,
                    widget,
                    timer: Some(timer),
                },
            );
            window.set_visible(true);
        }
    });
    glib::MainLoop::new(None, false).run();
    Ok(())
}
