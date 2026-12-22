//! Who is signed in. Codex keeps the sign-in itself, Strata only remembers who it was.

use serde_json::Value;

/// Compared in full before anything is sent. Two workspaces can share a user and a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub email: Option<String>,
    pub workspace: Option<String>,
    plan: Option<String>,
    user_id: Option<String>,
    pub(super) workspace_id: Option<String>,
}
impl Account {
    /// Reads the answer of `account/read`. None if it does not say who that is.
    pub(super) fn read(answer: &Value) -> Option<Self> {
        let text = |v: &Value| {
            let text = v.as_str().unwrap_or("").trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        let account = &answer["account"];
        let found = Self {
            email: text(&account["email"]),
            workspace: text(&account["workspaceName"]),
            plan: text(&account["planType"]),
            user_id: text(&answer["userId"]),
            workspace_id: text(&answer["workspaceRouting"]["chatgptAccountId"]),
        };
        (found.user_id.is_some() || found.email.is_some()).then_some(found)
    }
    /// "ChatGPT Plus"
    pub fn name(&self) -> String {
        let plan = self.plan.as_deref().unwrap_or("").replace('_', " ");
        let plan: String = plan.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(30).collect();
        let mut letters = plan.chars();
        match letters.next() {
            Some(first) if plan != "unknown" => {
                format!("ChatGPT {}{}", first.to_uppercase(), letters.as_str())
            }
            _ => "ChatGPT".into(),
        }
    }
    /// "builder@example.com   ·   Lab", or an empty text.
    pub fn details(&self) -> String {
        [&self.email, &self.workspace].into_iter().flatten().cloned().collect::<Vec<_>>().join("   ·   ")
    }
}

/// Whether the settings of Codex lead to OpenAI itself and not to another address.
pub fn is_standard(config: &Value) -> bool {
    let unset = |key: &str| config.get(key).is_none_or(Value::is_null);
    let chat = config["chatgpt_base_url"].as_str().unwrap_or("");
    config["model_provider"] == "openai"
        && config["model_providers"].get("openai").is_none()
        && unset("openai_base_url")
        && matches!(chat, "" | "https://chatgpt.com/backend-api" | "https://chatgpt.com/backend-api/")
}
/// Only the two sign-in pages of ChatGPT are ever opened.
pub fn is_sign_in_page(url: &str) -> bool {
    if url.bytes().any(|c| !c.is_ascii_graphic() || br#""\<>^`{|}"#.contains(&c)) {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    matches!(host.strip_suffix(":443").unwrap_or(host), "auth.openai.com" | "chatgpt.com")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names() {
        let named = |plan: Value| {
            Account::read(&json!({"userId": "u", "account": {"planType": plan}})).unwrap().name()
        };
        assert_eq!(named(json!("plus")), "ChatGPT Plus");
        assert_eq!(named(json!("  team_plan \n x")), "ChatGPT Team plan x");
        assert_eq!((named(json!("unknown")), named(Value::Null)), ("ChatGPT".into(), "ChatGPT".into()));
        let who = json!({"account": {"email": " a@b.example ", "workspaceName": ""}});
        assert_eq!(Account::read(&who).unwrap().details(), "a@b.example");
        assert_eq!(Account::read(&json!({"account": {"planType": "plus"}})), None);
    }
    #[test]
    fn pages() {
        for good in [
            "https://auth.openai.com/authorize?state=x",
            "https://chatgpt.com",
            "https://chatgpt.com:443/a#b",
            "https://auth.openai.com/a?b=c@d",
        ] {
            assert!(is_sign_in_page(good), "{good}");
        }
        for bad in [
            "http://auth.openai.com/",
            "https://auth.openai.com:8443/",
            "https://auth.openai.com.example.com/",
            "https://auth.openai.com@example.com/",
            "https://user@chatgpt.com/",
            "https://example.com/https://chatgpt.com/",
            "https://auth.openai.com\\@example.com/",
            "https://chatgpt.com/ a",
            "https://chatgpt.com/\n",
            "file:///C:/Windows",
            "",
        ] {
            assert!(!is_sign_in_page(bad), "{bad}");
        }
    }
    #[test]
    fn addresses() {
        assert!(is_standard(&json!({"model_provider": "openai", "openai_base_url": null})));
        assert!(is_standard(
            &json!({"model_provider": "openai", "chatgpt_base_url": "https://chatgpt.com/backend-api"})
        ));
        for bad in [
            json!({}),
            json!({"model_provider": "local"}),
            json!({"model_provider": "openai", "model_providers": {"openai": {}}}),
            json!({"model_provider": "openai", "openai_base_url": "https://custom.example/v1"}),
            json!({"model_provider": "openai", "openai_base_url": ""}),
            json!({"model_provider": "openai", "chatgpt_base_url": "https://custom.example/"}),
        ] {
            assert!(!is_standard(&bad), "{bad}");
        }
    }
}
