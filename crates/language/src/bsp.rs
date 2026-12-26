//! Build Server Protocol over an explicitly chosen stdio launcher.
use crate::session::{Pending, Result, Row, Worker, clip};
use serde_json::{Value, json};
use std::sync::Arc;

impl Worker {
    pub fn build_request(&mut self, name: &'static str, input: Value) -> Result<()> {
        let data = match name {
            "workspace/buildTargets" => json!({}),
            "buildTarget/run" => json!({"target":input}),
            _ => json!({"targets":[input]}),
        };
        self.request(name, data)
    }
    pub fn build_response(&mut self, p: Pending, v: &Value) -> Result<()> {
        match p.method {
            "build/initialize" => {
                self.view.caps = Arc::new(v["capabilities"].clone());
                self.notify("build/initialized", json!({}))?;
                self.view.ready = true;
                self.view.status =
                    format!("Ready · {}", v["displayName"].as_str().unwrap_or("BSP"));
                self.request("workspace/buildTargets", json!({}))?;
            }
            "workspace/buildTargets" => {
                self.targets = v["targets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(128)
                    .cloned()
                    .collect();
                let mut rows = Vec::new();
                for target in &self.targets {
                    let id = &target["id"];
                    let label = target["displayName"]
                        .as_str()
                        .or(id["uri"].as_str())
                        .unwrap_or("Unnamed target");
                    let mut row =
                        Row::text(label).link("Sources", "buildTarget/sources", id.clone());
                    for (cap, name, label) in [
                        ("canCompile", "buildTarget/compile", "Compile"),
                        ("canRun", "buildTarget/run", "Run"),
                        ("canTest", "buildTarget/test", "Test"),
                    ] {
                        if target["capabilities"][cap] == true {
                            row = row.link(label, name, id.clone());
                        }
                    }
                    if self.view.supports("dependencySourcesProvider") {
                        row = row.link("Dependencies", "buildTarget/dependencySources", id.clone());
                    }
                    rows.push(row);
                }
                if rows.is_empty() {
                    rows.push(Row::text("No build targets returned"));
                }
                self.view.results = Arc::new(rows);
            }
            "buildTarget/compile" | "buildTarget/test" | "buildTarget/run" => {
                let code = match v["statusCode"].as_u64() {
                    Some(1) => "OK",
                    Some(2) => "Error",
                    Some(3) => "Cancelled",
                    _ => "Unknown result",
                };
                self.view.log(&format!("{} · {code}", p.method));
                self.view.status = format!("{} · {code}", p.method);
            }
            "buildTarget/sources" | "buildTarget/dependencySources" => {
                let mut rows = Vec::new();
                for src in v["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .flat_map(|item| item["sources"].as_array().into_iter().flatten())
                    .take(512)
                {
                    let url = src.get("uri").unwrap_or(src);
                    rows.push(
                        Row::text(clip(url.as_str().unwrap_or_default(), 512)).location(
                            self.local(url),
                            0,
                            0,
                        ),
                    );
                }
                self.view.results = Arc::new(rows);
            }
            _ => (),
        }
        Ok(())
    }
}
