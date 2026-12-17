//! 预设只包含可编辑的公开参数。选择服务商不读取凭据，也不发起请求。
use super::*;
use crate::theme::Palette;
use glosel_core::config::draft::Engine;

#[derive(Clone, Copy)]
pub(super) struct Preset {
    pub name: &'static str,
    pub id: &'static str,
    pub url: &'static str,
    pub model: &'static str,
}

const fn preset(
    name: &'static str,
    id: &'static str,
    url: &'static str,
    model: &'static str,
) -> Preset {
    Preset {
        name,
        id,
        url,
        model,
    }
}

const PROVIDERS: [Preset; 8] = [
    preset("Google 翻译", "google-web", "", "网页翻译 · 无需密钥"),
    preset("Google Cloud", "google-cloud", "", "Cloud Translation v2"),
    preset(
        "OpenAI",
        "openai",
        "https://api.openai.com/v1",
        "gpt-4.1-mini",
    ),
    preset(
        "DeepSeek",
        "deepseek",
        "https://api.deepseek.com",
        "deepseek-flash",
    ),
    preset(
        "通义千问",
        "qwen",
        "https://dashscope.aliyuncs.com/compatible-mode/v1",
        "qwen-plus",
    ),
    preset(
        "硅基流动",
        "siliconflow",
        "https://api.siliconflow.cn/v1",
        "Pro/deepseek-ai/DeepSeek-R1",
    ),
    preset("Ollama", "ollama", "http://127.0.0.1:11434/v1", "qwen3:8b"),
    preset("自定义", "custom", "", ""),
];

impl Preset {
    pub(super) fn engine(self, taken: impl Fn(&str) -> bool) -> Engine<String> {
        let mut id = self.id.to_owned();
        if id == "custom" {
            return Engine::default();
        }
        let mut suffix = 2;
        while taken(&id) {
            id = format!("{}-{suffix}", self.id);
            suffix += 1;
        }
        Engine {
            id,
            base_url: self.url.into(),
            model: self.model.into(),
            ..Default::default()
        }
    }
}

impl Preferences {
    pub(super) fn providers(&self, p: Palette, window: &mut Window, cx: &Context<Self>) -> Div {
        let mut body = section(p);
        for pair in PROVIDERS.chunks(2) {
            let mut line = div().flex().gap_3();
            for &provider in pair {
                let builtin = self
                    .builtin
                    .iter()
                    .find(|f| f.read(cx).value() == Some(provider.id))
                    .cloned();
                let detail = if builtin
                    .as_ref()
                    .is_some_and(|b| self.draft.order.contains(b))
                {
                    "已启用 · 编辑服务"
                } else if provider.model.is_empty() {
                    "OpenAI 兼容服务"
                } else {
                    provider.model
                };
                line = line.child(
                    ui::action(p, provider.id, provider.name)
                        .flex_1()
                        .min_w_0()
                        .gap_3()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(p.divider)
                        .focusable()
                        .tab_stop(true)
                        .hover(move |s| s.bg(p.hover).border_color(p.accent))
                        .focus_visible(move |s| s.bg(p.highlight))
                        .child(translation::brand(
                            provider.id,
                            (!provider.url.is_empty()).then_some(provider.url),
                            p,
                        ))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(title(p, provider.name))
                                .child(div().text_color(p.muted).truncate().child(detail)),
                        )
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.open_editor(builtin.as_ref(), false, Some(provider), w, cx);
                        })),
                );
            }
            body = body.child(line);
        }
        let cancel = button(p, "cancel-provider", "取消", false)
            .on_click(cx.listener(|this, _, w, cx| this.cancel_editor(w, cx)));
        self.dialog(
            "选择翻译服务",
            body,
            row().justify_end().child(cancel),
            &self.provider_scroll,
            window,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, PROVIDERS};

    #[test]
    fn all_presets_validate_without_keys_or_fallback_authorization() {
        let mut draft = Config::parse("version=1").unwrap().draft();
        for provider in PROVIDERS {
            if !provider.url.is_empty() {
                let engine = provider.engine(|_| false);
                draft.order.push(engine.id.clone());
                draft.engines.push(engine);
            }
        }
        assert_eq!(draft.engines.len(), 5);
        let config = draft.validate().unwrap();
        assert!(!config.allows_fallback());
        assert_eq!(
            PROVIDERS[3]
                .engine(|id| matches!(id, "deepseek" | "deepseek-2"))
                .id,
            "deepseek-3"
        );
        assert!(PROVIDERS[7].engine(|_| false).id.is_empty());
    }
}
