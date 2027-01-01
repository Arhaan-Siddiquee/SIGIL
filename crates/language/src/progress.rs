//! Server-assigned work tokens are scoped to one connection. Keep a bounded
//! snapshot for the panel, separate from request responses and partial results.
use crate::session::{Result, Worker, clip};
use serde_json::{Value, json};

#[derive(Default, Clone)]
pub(crate) struct Work {
    pub token: Value,
    pub title: String,
    pub message: String,
    pub percentage: Option<u8>,
    pub cancellable: bool,
    pub cancelling: bool,
}

#[derive(Default, Clone)]
pub(crate) struct Progress(Vec<Work>);
impl Progress {
    pub fn active(&self) -> impl Iterator<Item = &Work> {
        self.0.iter().filter(|w| !w.title.is_empty())
    }

    pub fn create(&mut self, token: &Value) -> Result<()> {
        if !(token.as_i64().is_some_and(|i| i32::try_from(i).is_ok())
            || token.as_str().is_some_and(|s| s.len() <= 256))
        {
            return Err("Invalid progress token".into());
        }
        if self.0.len() >= 32 || self.0.iter().any(|w| &w.token == token) {
            return Err("Duplicate or excessive progress tokens".into());
        }
        self.0.push(Work {
            token: token.clone(),
            ..Default::default()
        });
        Ok(())
    }

    pub fn update(&mut self, params: &Value) -> Option<String> {
        let token = &params["token"];
        let value = &params["value"];
        let kind = value["kind"].as_str()?;
        let idx = self.0.iter().position(|w| &w.token == token)?;
        let progress = &mut self.0[idx];
        match kind {
            "begin" if progress.title.is_empty() => {
                progress.title = clip(value["title"].as_str()?.trim(), 160);
                progress.cancellable = value["cancellable"] == true;
            }
            "report" if !progress.title.is_empty() => {
                if let Some(b) = value["cancellable"].as_bool() {
                    progress.cancellable = b
                }
            }
            "end" => {
                let done = self.0.remove(idx);
                return value["message"]
                    .as_str()
                    .map(|m| format!("{} · {}", done.title, clip(m, 256)));
            }
            _ => return None,
        }
        if let Some(p) = value["percentage"].as_u64().filter(|p| *p <= 100) {
            progress.percentage = Some(p as u8)
        }
        if let Some(message) = value["message"].as_str() {
            progress.message = clip(message, 256)
        }
        None
    }
    fn can_cancel(&mut self, token: &Value) -> Result<&mut Work> {
        self.0
            .iter_mut()
            .find(|w| &w.token == token && !w.cancelling && w.cancellable)
            .ok_or_else(|| "This task no longer accepts cancellation".into())
    }
}
impl Worker {
    pub fn cancel_work(&mut self, token: Value) -> Result<()> {
        self.view.progress.can_cancel(&token)?;
        self.notify("window/workDoneProgress/cancel", json!({"token":token}))?;
        self.view.progress.can_cancel(&token)?.cancelling = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parallel_progress_is_typed_cancellable_and_bounded() {
        let mut state = Progress::default();
        assert!(state.create(&Value::Null).is_err());
        let one = json!(1);
        let other = json!("1");
        for t in [&one, &other] {
            state.create(t).unwrap();
            assert!(state.create(t).is_err());
            state
                .update(&json!({"token":t,"value":{"kind":"begin","title":"Scan","percentage":5}}));
        }
        assert!(state.can_cancel(&one).is_err());
        state.update(&json!({"token":one,"value":{"kind":"report","message":"Reading","percentage":75,"cancellable":true}}));
        let w = state.can_cancel(&one).unwrap();
        assert_eq!(w.title, "Scan");
        assert_eq!(w.percentage, Some(75));
        w.cancelling = true;
        assert!(state.can_cancel(&one).is_err());
        state.update(&json!({"token":other,"value":{"kind":"report","percentage":101}}));
        assert_eq!(
            state
                .update(&json!({"token":one,"value":{"kind":"end","message":"Stopped"}}))
                .unwrap(),
            "Scan · Stopped"
        );
        assert_eq!(state.active().count(), 1);
        assert_eq!(state.active().next().unwrap().percentage, Some(5));
        for n in 1..32 {
            state.create(&json!(n)).unwrap()
        }
        assert!(state.create(&json!(50)).is_err());
    }
}
