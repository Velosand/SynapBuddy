use super::*;

impl Session {
    fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finish(window, cx) {
            return;
        }
        self.cloud.disconnect();
        self.cloud.signing_in = true;
        self.cloud.setup = true;
        self.cloud.notice = None;
        self.cloud.input.as_ref().unwrap().update(cx, |field, cx| {
            field.open("", window, cx);
            field.set_placeholder(tr(cx, "cloud-code"));
        });
        cx.open_url(&format!("{}/auth", endpoint()));
        cx.notify();
    }

    pub(in crate::workspace) fn setup_screen(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let text = |key| div().text_color(rgb(t.muted)).child(tr(cx, key));
        let title = |key| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(t.ui_size + 6.))
                .child(tr(cx, key))
        };
        let card = || {
            column()
                .gap_3()
                .w_full()
                .border_1()
                .border_color(rgb(t.border))
                .bg(rgb(t.surface))
                .rounded(px(t.radius))
                .p_5()
        };
        let local = |cx: &Context<Self>| {
            button("local", tr(cx, "cloud-use-local"), t)
                .border_1()
                .border_color(rgb(t.border))
                .on_click(cx.listener(|this, _, w, cx| this.choose_local(w, cx)))
        };
        let mut content = column().w_full().max_w(px(484.)).gap_4().child(
            div()
                .text_size(px(t.ui_size + 13.))
                .font_weight(FontWeight::BOLD)
                .child("SynapBuddy"),
        );
        if self.cloud.signing_in {
            content =
                content
                    .child(title("cloud-connect"))
                    .child(text("cloud-code-help"))
                    .child(
                        row().gap_2().child(
                            button("signin", tr(cx, "cloud-browser"), t)
                                .text_color(rgb(t.accent))
                                .on_click(cx.listener(|this, _, w, cx| this.sign_in(w, cx))),
                        ),
                    )
                    .child(
                        div()
                            .bg(rgb(t.surface))
                            .rounded(px(t.radius))
                            .border_1()
                            .border_color(rgb(t.border))
                            .h(px(64.))
                            .p_2()
                            .child(self.cloud.input.as_ref().unwrap().clone()),
                    )
                    .child(
                        row()
                            .gap_2()
                            .flex_wrap()
                            .child(primary("redeem", tr(cx, "cloud-redeem"), t).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let code = this
                                        .cloud
                                        .input
                                        .as_ref()
                                        .unwrap()
                                        .read(cx)
                                        .text()
                                        .trim()
                                        .to_string();
                                    if code.len() == 32
                                        && code.bytes().all(|b| b.is_ascii_hexdigit())
                                    {
                                        this.cloud.request(
                                            Action::Login,
                                            "/auth/redeem",
                                            Some(json!({"token":code})),
                                        );
                                    } else {
                                        this.cloud.notice = Some("cloud-denied")
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(local(cx)),
                    );
            if let Some(id) = self.cloud.resume
                && self.cloud.token.is_none()
            {
                content = content.child(
                    row().child(
                        button("cache", tr(cx, "cloud-cache"), t)
                            .text_color(rgb(t.accent))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if this.cloud.workspace == Some(id) {
                                    this.cloud.setup = false;
                                    this.cloud.signing_in = false;
                                    this.show_current(w, cx);
                                } else if let Err(e) = this.open_cloud(id, w, cx) {
                                    this.problem(e, cx);
                                }
                            })),
                    ),
                );
            }
        } else if self.cloud.first {
            content = content.child(title("cloud-loading")).child(local(cx));
        } else {
            content = content
                .child(title("cloud-welcome"))
                .child(text("cloud-choice"))
                .child(
                    card()
                        .child(title("cloud-local"))
                        .child(text("cloud-local-help"))
                        .child(
                            row().child(
                                primary("start-local", tr(cx, "cloud-use-local"), t).on_click(
                                    cx.listener(|this, _, w, cx| this.choose_local(w, cx)),
                                ),
                            ),
                        ),
                )
                .child(
                    card()
                        .child(title("cloud-title"))
                        .child(text("cloud-cloud-help"))
                        .child(
                            row().child(
                                button("start-cloud", tr(cx, "cloud-connect"), t)
                                    .border_1()
                                    .border_color(rgb(t.accent))
                                    .text_color(rgb(t.accent))
                                    .on_click(cx.listener(|this, _, w, cx| this.sign_in(w, cx))),
                            ),
                        ),
                );
        }
        if let Some(key) = self.cloud.notice {
            content = content.child(text(key));
        }
        if let Some(error) = &self.message {
            content = content.child(div().text_color(rgb(t.danger)).child(error.clone()));
        }
        column().size_full().child(
            column().id("setup").size_full().overflow_y_scroll().child(
                column()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .min_h_full()
                    .p_5()
                    .child(content),
            ),
        )
    }

    pub(in crate::workspace) fn account_panel(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let btn = |key: &'static str| {
            button(key, tr(cx, key), t)
                .border_1()
                .border_color(rgb(t.border))
        };
        let mut panel = column()
            .gap_2()
            .pb_3()
            .border_b_1()
            .border_color(rgb(t.border))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(t.ui_size + 2.))
                    .child(tr(cx, "cloud-account")),
            );
        if let Some(id) = self.cloud.workspace {
            panel = panel.child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .items_center()
                    .child(tr(cx, self.cloud.status()))
                    .child(btn("cloud-refresh").on_click(cx.listener(|this, _, _, cx| {
                        this.cloud.request(Action::List, "/v1/workspaces", None);
                        cx.notify()
                    })))
                    .child(
                        btn("cloud-disconnect")
                            .on_click(cx.listener(|this, _, w, cx| this.choose_local(w, cx))),
                    ),
            );
            if self.cloud.token.is_none() {
                return panel.child(
                    row().child(
                        btn("cloud-connect")
                            .on_click(cx.listener(|this, _, w, cx| this.sign_in(w, cx))),
                    ),
                );
            }
            let mut list = row().flex_wrap().gap_2();
            let mut owner = false;
            let mut team = false;
            for space in &self.cloud.spaces {
                let Ok(key) = serde_json::from_value::<Uuid>(space["id"].clone()) else {
                    continue;
                };
                let active = id == key;
                if active {
                    owner = space["role"] == "owner";
                    team = space["personal"] == false;
                }
                if space["role"] == "viewer" {
                    continue;
                }
                let name = if space["personal"] == true {
                    tr(cx, "cloud-personal")
                } else {
                    space["name"].as_str().unwrap_or("").into()
                };
                list = list.child(
                    button(SharedString::from(key.to_string()), name, t)
                        .when(active, |s| s.bg(rgb(t.selected)).text_color(rgb(t.accent)))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if let Err(e) = this.open_cloud(key, w, cx) {
                                this.problem(e, cx)
                            }
                        })),
                );
            }
            panel = panel
                .child(list)
                .child(
                    div()
                        .text_color(rgb(t.muted))
                        .child(tr(cx, "cloud-team-help")),
                )
                .child(
                    div()
                        .h(px(54.))
                        .p_2()
                        .bg(rgb(t.surface))
                        .rounded(px(t.radius))
                        .child(self.cloud.input.as_ref().unwrap().clone()),
                );
            let mut controls = row()
                .flex_wrap()
                .gap_2()
                .child(btn("cloud-create").on_click(cx.listener(|this, _, _, cx| {
                    let name = this
                        .cloud
                        .input
                        .as_ref()
                        .unwrap()
                        .read(cx)
                        .text()
                        .trim()
                        .to_owned();
                    if !name.is_empty() {
                        this.cloud.request(
                            Action::Created,
                            "/v1/workspaces",
                            Some(json!({"name":name})),
                        );
                        cx.notify()
                    }
                })))
                .child(btn("cloud-join").on_click(cx.listener(|this, _, _, cx| {
                    let code = this
                        .cloud
                        .input
                        .as_ref()
                        .unwrap()
                        .read(cx)
                        .text()
                        .trim()
                        .to_owned();
                    if !code.is_empty() {
                        this.cloud
                            .request(Action::Created, "/v1/join", Some(json!({"code":code})));
                        cx.notify()
                    }
                })));
            if owner && team {
                controls = controls
                    .child(
                        btn("cloud-invite").on_click(cx.listener(move |this, _, _, cx| {
                            this.cloud.request(
                                Action::Invite,
                                &format!("/v1/workspaces/{id}/invites"),
                                Some(json!({"role":"editor"})),
                            );
                            cx.notify()
                        })),
                    )
                    .child(
                        btn("cloud-members").on_click(cx.listener(move |this, _, _, cx| {
                            this.cloud.request(
                                Action::Members,
                                &format!("/v1/workspaces/{id}/members"),
                                None,
                            );
                            cx.notify()
                        })),
                    );
            }
            if owner {
                controls = controls.child(btn("cloud-history").on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.cloud.request(
                            Action::History,
                            &format!("/v1/workspaces/{id}/history"),
                            None,
                        );
                        cx.notify()
                    },
                )));
            }
            controls =
                controls.child(btn("cloud-billing").on_click(cx.listener(|this, _, _, cx| {
                    this.cloud
                        .request(Action::Billing, "/v1/billing/status", None);
                    cx.notify()
                })));
            panel = panel.child(controls);
            let billing = &self.cloud.billing;
            if !billing.is_null() {
                if billing["enabled"] == true {
                    let portal = billing["customer"] == true;
                    panel = panel.child(
                        row()
                            .items_center()
                            .gap_2()
                            .child(tr(
                                cx,
                                if billing["entitled"] == true {
                                    "cloud-paid"
                                } else {
                                    "cloud-free"
                                },
                            ))
                            .child(
                                btn(if portal {
                                    "cloud-portal"
                                } else {
                                    "cloud-upgrade"
                                })
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.cloud.request(
                                            Action::Payment,
                                            if portal {
                                                "/v1/billing/portal"
                                            } else {
                                                "/v1/billing/checkout"
                                            },
                                            Some(json!({})),
                                        );
                                        cx.notify()
                                    },
                                )),
                            ),
                    );
                } else {
                    panel = panel.child(tr(cx, "cloud-disabled"))
                }
            }
            for member in &self.cloud.members {
                if member["role"] == "owner" {
                    continue;
                }
                let Some(user) = member["user"].as_str() else {
                    continue;
                };
                let url = format!("/v1/workspaces/{id}/members/{user}");
                panel = panel.child(
                    row().gap_2().items_center().child(user.to_owned()).child(
                        button(
                            SharedString::from(user.to_owned()),
                            tr(cx, "cloud-remove"),
                            t,
                        )
                        .text_color(rgb(t.danger))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.cloud.request(Action::Removed, &url, None);
                            cx.notify()
                        })),
                    ),
                );
            }
            for item in &self.cloud.history {
                let Some(version) = item["version"].as_i64() else {
                    continue;
                };
                let date = item["created_at"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(19)
                    .collect::<String>()
                    .replace('T', " ");
                panel = panel.child(
                    row()
                        .flex_wrap()
                        .gap_2()
                        .items_center()
                        .child(format!("v{version} · {date} UTC"))
                        .child(
                            button(
                                SharedString::from(format!("restore-{version}")),
                                tr(cx, "cloud-recover"),
                                t,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.cloud.request(
                                        Action::Created,
                                        &format!("/v1/workspaces/{id}/history/{version}"),
                                        Some(json!({})),
                                    );
                                    cx.notify()
                                },
                            )),
                        ),
                );
            }
        } else {
            panel = panel
                .child(
                    div()
                        .text_color(rgb(t.muted))
                        .child(tr(cx, "cloud-cloud-help")),
                )
                .child(
                    row().child(
                        btn("cloud-connect")
                            .on_click(cx.listener(|this, _, w, cx| this.sign_in(w, cx))),
                    ),
                );
        }
        if let Some(key) = self.cloud.notice {
            panel = panel.child(div().text_color(rgb(t.accent)).child(tr(cx, key)));
        }
        panel
    }
}
