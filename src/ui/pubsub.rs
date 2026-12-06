//! Pub/Sub tab (Redis): listen to channels and publish to them.
//!
//! The top strip takes channel names separated by spaces or commas (names
//! with `*`, `?` or `[` are patterns, `PSUBSCRIBE`) and starts / stops one
//! subscription; the driver holds it on a connection of its own
//! (`DbSession::subscribe`). Messages stream into a virtual list, newest
//! at the bottom, which follows them unless the user scrolled up; at most
//! [`MAX_MESSAGES`] are kept. The bottom strip publishes a message
//! (`PUBLISH`) and reports how many subscribers received it.
//!
//! Stale guards: `sub_id` (a new subscription or Stop ends the old
//! stream's task), `publish_id` (only the latest publish reports).
//! Closing the tab drops the view, its task and with it the stream: the
//! driver ends the subscription.

use std::collections::VecDeque;

use gpui::prelude::*;
use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, ScrollStrategy, SharedString, Styled,
    Subscription, Task, UniformListScrollHandle, Window, div, px, uniform_list,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{Disableable, Icon, IconName, h_flex, v_flex};

use crate::core::model::Value;
use crate::core::session::{CancelToken, PubSubMessage, SessionHandle};
use crate::ui::theme;

/// Messages kept in the list (oldest dropped first).
pub const MAX_MESSAGES: usize = 1000;

pub struct PubSubView {
    session: SessionHandle,
    channels: Entity<InputState>,
    publish_to: Entity<InputState>,
    message: Entity<InputState>,
    messages: VecDeque<PubSubMessage>,
    /// The channels of the running subscription.
    listening: Option<Vec<String>>,
    starting: bool,
    cancel: Option<CancelToken>,
    sub_id: u64,
    publish_id: u64,
    error: Option<String>,
    /// The last publish's outcome.
    published: Option<String>,
    scroll: UniformListScrollHandle,
    /// The list sticks to the newest message.
    follow: bool,
    _stream: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

/// The channel list typed in the strip: split on spaces and commas.
pub fn parse_channels(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in text.split([' ', ',', '\t']).map(str::trim).filter(|c| !c.is_empty()) {
        if !out.iter().any(|o| o == c) {
            out.push(c.to_string());
        }
    }
    out
}

impl PubSubView {
    pub fn new(session: SessionHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let channels = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("pubsub.channels_ph")));
        let publish_to = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("pubsub.channel_ph")));
        let message = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("pubsub.message_ph")));
        let subs = vec![
            cx.subscribe_in(&channels, window, |this, _, ev, _, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.subscribe(cx);
                }
            }),
            cx.subscribe_in(&message, window, |this, _, ev, _, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.publish(cx);
                }
            }),
        ];
        Self {
            session,
            channels,
            publish_to,
            message,
            messages: VecDeque::new(),
            listening: None,
            starting: false,
            cancel: None,
            sub_id: 0,
            publish_id: 0,
            error: None,
            published: None,
            scroll: UniformListScrollHandle::new(),
            follow: true,
            _stream: None,
            _subs: subs,
        }
    }

    fn busy(&self) -> bool {
        self.starting || self.listening.is_some()
    }

    /// Start a subscription to the typed channels (replacing a running one).
    fn subscribe(&mut self, cx: &mut Context<Self>) {
        let channels = parse_channels(&self.channels.read(cx).value());
        if channels.is_empty() {
            self.error = Some(tr!("pubsub.need_channel").into());
            cx.notify();
            return;
        }
        self.stop(cx);
        self.sub_id += 1;
        let id = self.sub_id;
        let cancel = CancelToken::new();
        self.cancel = Some(cancel.clone());
        self.starting = true;
        self.error = None;
        cx.notify();
        let rx = self.session.subscribe(channels.clone(), cancel);
        self._stream = Some(cx.spawn(async move |this, cx| {
            let mut stream = match rx.await {
                Ok(Ok(stream)) => stream,
                Ok(Err(e)) => {
                    let _ = this.update(cx, |v, cx| {
                        if v.sub_id == id {
                            v.starting = false;
                            v.error = Some(e.message().to_string());
                            cx.notify();
                        }
                    });
                    return;
                }
                Err(_) => return,
            };
            let started = this.update(cx, |v, cx| {
                if v.sub_id != id {
                    return false; // stopped or replaced meanwhile
                }
                v.starting = false;
                v.listening = Some(channels);
                cx.notify();
                true
            });
            if !matches!(started, Ok(true)) {
                return;
            }
            while let Some(item) = stream.recv().await {
                let alive = this.update(cx, |v, cx| {
                    if v.sub_id != id {
                        return false;
                    }
                    match item {
                        Ok(m) => v.push(m),
                        Err(e) => {
                            v.listening = None;
                            v.cancel = None;
                            v.error = Some(e.message().to_string());
                        }
                    }
                    cx.notify();
                    true
                });
                if !matches!(alive, Ok(true)) {
                    return;
                }
            }
            // The driver ended the stream (connection closed).
            let _ = this.update(cx, |v, cx| {
                if v.sub_id == id && v.listening.is_some() {
                    v.listening = None;
                    v.cancel = None;
                    cx.notify();
                }
            });
        }));
    }

    fn push(&mut self, m: PubSubMessage) {
        if self.messages.len() >= MAX_MESSAGES {
            self.messages.pop_front();
        }
        self.messages.push_back(m);
        if self.follow {
            self.scroll.scroll_to_item(self.messages.len() - 1, ScrollStrategy::Bottom);
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.cancel.take() {
            c.cancel();
        }
        self.sub_id += 1;
        self.listening = None;
        self.starting = false;
        self._stream = None;
        cx.notify();
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        let channel = self.publish_to.read(cx).value().trim().to_string();
        let channel = if channel.is_empty() {
            // Default: the one channel being listened to, so a test message
            // shows up right away.
            match self.listening.as_deref() {
                Some([only]) if !only.contains(['*', '?', '[']) => only.clone(),
                _ => {
                    self.error = Some(tr!("pubsub.need_publish_channel").into());
                    cx.notify();
                    return;
                }
            }
        } else {
            channel
        };
        let text = self.message.read(cx).value().to_string();
        self.publish_id += 1;
        let id = self.publish_id;
        self.error = None;
        let rx = self.session.publish(channel.clone(), text);
        cx.spawn(async move |this, cx| {
            let res = rx.await;
            let _ = this.update(cx, |v, cx| {
                if v.publish_id != id {
                    return;
                }
                match res {
                    Ok(Ok(n)) => {
                        v.published = Some(tr!("pubsub.published", n = n, channel = channel).to_string());
                    }
                    Ok(Err(e)) => v.error = Some(e.message().to_string()),
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.messages.clear();
        self.follow = true;
        cx.notify();
    }
}

fn payload_text(v: &Value) -> String {
    // One line: payloads are often JSON with newlines.
    v.display().replace(['\r', '\n'], " ")
}

impl Render for PubSubView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let status: SharedString = if let Some(e) = &self.error {
            e.clone().into()
        } else if self.starting {
            tr!("pubsub.connecting")
        } else if let Some(ch) = &self.listening {
            tr!("pubsub.listening", channels = ch.join(", "), n = self.messages.len())
        } else {
            tr!("pubsub.idle")
        };
        let strip = || {
            h_flex()
                .h(theme::scaled(theme::TOOLBAR_H))
                .flex_none()
                .items_center()
                .gap_2()
                .px_2()
                .bg(p.toolbar)
                .border_color(p.toolbar_border)
        };
        let top = strip()
            .border_b_1()
            .child(div().w(px(280.)).child(Input::new(&self.channels)))
            .child(if self.busy() {
                Button::new("pubsub-stop")
                    .danger()
                    .icon(Icon::empty().path("icons/stop.svg"))
                    .label(tr!("pubsub.stop"))
                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
            } else {
                Button::new("pubsub-subscribe")
                    .primary()
                    .icon(Icon::empty().path("icons/radio.svg"))
                    .label(tr!("pubsub.subscribe"))
                    .on_click(cx.listener(|this, _, _, cx| this.subscribe(cx)))
            })
            .child(
                Button::new("pubsub-clear")
                    .ghost()
                    .icon(IconName::Delete)
                    .tooltip(tr!("pubsub.clear"))
                    .disabled(self.messages.is_empty())
                    .on_click(cx.listener(|this, _, _, cx| this.clear(cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::scaled(theme::TEXT_SM))
                    .text_color(if self.error.is_some() { p.conn_err } else { p.muted_fg })
                    .child(status),
            );

        let row_h = theme::scaled(theme::ROW_DENSE_H);
        let list = if self.messages.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(theme::scaled(theme::TEXT_SM))
                .text_color(p.muted_fg)
                .child(if self.listening.is_some() { tr!("pubsub.waiting") } else { tr!("pubsub.empty") })
                .into_any_element()
        } else {
            let entity = cx.entity();
            uniform_list("pubsub-messages", self.messages.len(), move |range, _, cx| {
                let v = entity.read(cx);
                let p = theme::palette(cx);
                range
                    .filter_map(|i| v.messages.get(i).map(|m| (i, m)))
                    .map(|(i, m)| {
                        h_flex()
                            .id(i)
                            .h(row_h)
                            .px_2()
                            .gap_3()
                            .items_center()
                            .text_size(theme::scaled(theme::TEXT_MD))
                            .when(i % 2 == 1, |r| r.bg(p.table_row_alt))
                            .child(
                                div()
                                    .flex_none()
                                    .font_family(theme::MONO_FONT)
                                    .text_color(p.muted_fg)
                                    .child(m.received.format("%H:%M:%S%.3f").to_string()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .max_w(px(240.))
                                    .truncate()
                                    .text_color(p.primary)
                                    .child(m.channel.clone()),
                            )
                            .when_some(m.pattern.clone(), |r, pat| {
                                r.child(
                                    div()
                                        .flex_none()
                                        .text_size(theme::scaled(theme::TEXT_XS))
                                        .text_color(p.muted_fg)
                                        .child(pat),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(theme::MONO_FONT)
                                    .text_color(p.foreground)
                                    .child(payload_text(&m.payload)),
                            )
                    })
                    .collect()
            })
            .track_scroll(&self.scroll)
            .flex_1()
            .on_scroll(cx.listener(|this, _: &gpui::ScrollEvent, _, cx| {
                // Scrolled away from the bottom: stop following; back at
                // the bottom: follow again.
                let state = this.scroll.0.borrow();
                let max = state.base_handle.max_offset().y;
                let at = -state.base_handle.offset().y;
                drop(state);
                this.follow = max - at < px(theme::SPACE_XS);
                cx.notify();
            }))
            .into_any_element()
        };

        let bottom = strip()
            .border_t_1()
            .child(div().w(px(200.)).child(Input::new(&self.publish_to)))
            .child(div().flex_1().min_w_0().child(Input::new(&self.message)))
            .child(
                Button::new("pubsub-publish")
                    .icon(IconName::ArrowUp)
                    .label(tr!("pubsub.publish"))
                    .on_click(cx.listener(|this, _, _, cx| this.publish(cx))),
            )
            .when_some(self.published.clone(), |s, text| {
                s.child(
                    div()
                        .flex_none()
                        .text_size(theme::scaled(theme::TEXT_SM))
                        .text_color(p.muted_fg)
                        .child(text),
                )
            });

        v_flex().size_full().bg(p.background).child(top).child(list).child(bottom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_lists_split_on_spaces_and_commas() {
        assert_eq!(parse_channels(" news, user:* news\tlogs "), ["news", "user:*", "logs"]);
        assert!(parse_channels(" , ").is_empty());
    }
}
