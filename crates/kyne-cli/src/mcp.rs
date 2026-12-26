//! Slim 5-tool MCP stdio JSON-RPC 2.0 server (total tools/list schema strictly < 1,000 tokens).

use kyne_core::{KYNE_SPEC, Rgba8, parse_scene, serialize_scene};
use kyne_cpu::{FrameBuffer, evaluate_and_autofix, list_sequence_frames, render_frames_parallel};
use kyne_encode::{EncoderBackend, available_encoders};
use serde_json::{Value, json};
use std::io::{BufRead, Write};

pub fn mcp_tools_schema() -> Value {
    json!([
        {
            "name": "kyne_spec",
            "description": "Return compact (<1k tokens) Kyne-Pipe DSL reference.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "kyne_eval",
            "description": "Deterministic QC (black frame, silent audio, text clip/safe-area, A/V sync, overexposure) with optional autofix.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "script": { "type": "string" },
                    "autofix": { "type": "boolean" }
                },
                "required": ["script"]
            }
        },
        {
            "name": "kyne_preview",
            "description": "Render multi-frame Contact Sheet PNG for visual review.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "script": { "type": "string" },
                    "out": { "type": "string" },
                    "cols": { "type": "integer" },
                    "rows": { "type": "integer" }
                },
                "required": ["script", "out"]
            }
        },
        {
            "name": "kyne_render",
            "description": "Render Kyne script to .mp4 (H.264+AAC), .png, or .wav.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "script": { "type": "string" },
                    "out": { "type": "string" },
                    "frame": { "type": "integer" },
                    "cpu": { "type": "boolean" }
                },
                "required": ["script", "out"]
            }
        },
        {
            "name": "kyne_inspect",
            "description": "Inspect timeline, layers, bary sequences, and GPU/encoder capabilities.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "script": { "type": "string" }
                }
            }
        }
    ])
}

pub fn run_mcp_stdio(bin_name: &str) -> Result<(), String> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for line_res in stdin.lock().lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                });
                let _ = writeln!(out, "{err_resp}");
                let _ = out.flush();
                continue;
            }
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or(Value::Null);

        // Notifications (no id) require no response.
        if id.is_none() {
            continue;
        }
        let resp = handle_rpc(bin_name, id.unwrap(), method, &params);
        let _ = writeln!(out, "{resp}");
        let _ = out.flush();
    }
    Ok(())
}

pub fn handle_rpc(bin_name: &str, id: Value, method: &str, params: &Value) -> Value {
    match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": bin_name, "version": env!("CARGO_PKG_VERSION") }
            }
        }),
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": mcp_tools_schema() }
        }),
        "tools/call" => {
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call_tool(tool_name, &args) {
                Ok(text) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": text }],
                        "isError": false
                    }
                }),
                Err(err) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": err }],
                        "isError": true
                    }
                }),
            }
        }
        other => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("method not found: {other}") }
        }),
    }
}

fn load_script_or_path(raw: &str) -> Result<kyne_core::Scene, String> {
    let text = if !raw.contains('\n') && std::path::Path::new(raw).exists() {
        std::fs::read_to_string(raw).map_err(|e| format!("read {raw}: {e}"))?
    } else {
        raw.to_string()
    };
    parse_scene(&text).map_err(|e| format!("parse error: {e}"))
}

fn call_tool(name: &str, args: &Value) -> Result<String, String> {
    match name {
        "kyne_spec" => Ok(KYNE_SPEC.to_string()),
        "kyne_eval" => {
            let script = args
                .get("script")
                .and_then(Value::as_str)
                .ok_or("missing `script`")?;
            let autofix = args
                .get("autofix")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let scene = load_script_or_path(script)?;
            let (report, fixed) = evaluate_and_autofix(&scene, autofix);
            let mut payload = serde_json::to_value(&report).unwrap_or(json!({}));
            if autofix {
                payload["fixed_scene_json"] = Value::String(serialize_scene(&fixed));
            }
            Ok(serde_json::to_string_pretty(&payload).unwrap_or_default())
        }
        "kyne_preview" => {
            let script = args
                .get("script")
                .and_then(Value::as_str)
                .ok_or("missing `script`")?;
            let out = args
                .get("out")
                .and_then(Value::as_str)
                .ok_or("missing `out`")?;
            let cols = args.get("cols").and_then(Value::as_u64).unwrap_or(4).clamp(1, 8) as u32;
            let rows = args.get("rows").and_then(Value::as_u64).unwrap_or(2).clamp(1, 8) as u32;
            let scene = load_script_or_path(script)?;
            let count = (cols * rows) as usize;
            let total = scene.total_frames();
            let indices: Vec<u32> = (0..count)
                .map(|k| {
                    if count <= 1 {
                        0
                    } else {
                        ((k as f32 / (count - 1) as f32) * (total.saturating_sub(1)) as f32).round()
                            as u32
                    }
                })
                .collect();
            let frames = render_frames_parallel(&scene, &indices);
            let sheet = FrameBuffer::build_contact_sheet(
                &frames,
                cols,
                480,
                14,
                Rgba8::new(10, 12, 18, 255),
            );
            sheet.save_png(out)?;
            Ok(json!({
                "ok": true,
                "out": out,
                "frames": frames.len(),
                "width": sheet.width,
                "height": sheet.height
            })
            .to_string())
        }
        "kyne_render" => {
            let script = args
                .get("script")
                .and_then(Value::as_str)
                .ok_or("missing `script`")?;
            let out = args
                .get("out")
                .and_then(Value::as_str)
                .ok_or("missing `out`")?;
            let frame = args.get("frame").and_then(Value::as_u64).unwrap_or(0) as u32;
            let force_cpu = args.get("cpu").and_then(Value::as_bool).unwrap_or(false);
            let scene = load_script_or_path(script)?;
            crate::render_scene_to_path(&scene, std::path::Path::new(out), frame, force_cpu, EncoderBackend::Auto)?;
            Ok(json!({
                "ok": true,
                "out": out,
                "width": scene.canvas.width,
                "height": scene.canvas.height,
                "fps": scene.canvas.fps,
                "total_frames": scene.total_frames()
            })
            .to_string())
        }
        "kyne_inspect" => {
            let mut info = json!({
                "version": env!("CARGO_PKG_VERSION"),
                "gpu_compiled": cfg!(feature = "gpu"),
                "encoders": available_encoders(),
            });
            if let Some(script) = args.get("script").and_then(Value::as_str) {
                let scene = load_script_or_path(script)?;
                let mut seqs = Vec::new();
                for l in &scene.layers {
                    if let kyne_core::LayerKind::Sequence { dir, pattern, .. } = &l.kind {
                        let list = list_sequence_frames(dir, pattern.as_deref());
                        seqs.push(json!({ "id": l.id, "dir": dir, "frames": list.len() }));
                    }
                }
                info["scene"] = json!({
                    "width": scene.canvas.width,
                    "height": scene.canvas.height,
                    "fps": scene.canvas.fps,
                    "duration": scene.canvas.duration,
                    "total_frames": scene.total_frames(),
                    "layers": scene.layers.len(),
                    "animations": scene.animations.len(),
                    "audio_tracks": scene.audio.len(),
                    "sequences": seqs,
                });
            }
            Ok(serde_json::to_string_pretty(&info).unwrap_or_default())
        }
        other => Err(format!("unknown MCP tool `{other}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kyne_core::spec::estimate_tokens;

    #[test]
    fn mcp_five_tools_schema_strictly_under_1000_tokens() {
        let tools = mcp_tools_schema();
        assert_eq!(tools.as_array().unwrap().len(), 5);
        let serialized = serde_json::to_string(&tools).unwrap();
        let tokens = estimate_tokens(&serialized);
        assert!(
            tokens < 1000,
            "Slim 5-tool MCP schema exceeded 1,000 tokens: {tokens} tokens ({} bytes)",
            serialized.len()
        );
    }

    #[test]
    fn mcp_json_rpc_initialize_list_and_eval_work() {
        let init = handle_rpc("kyne", json!(1), "initialize", &json!({}));
        assert!(init["result"]["serverInfo"]["name"] == "kyne");

        let list = handle_rpc("kyne", json!(2), "tools/list", &json!({}));
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 5);

        let eval = handle_rpc(
            "kyne",
            json!(3),
            "tools/call",
            &json!({
                "name": "kyne_eval",
                "arguments": {
                    "script": "canvas 640x360 @30 dur=1.0 bg=#000000\naudio a synth=pad vol=-90db",
                    "autofix": true
                }
            }),
        );
        assert_eq!(eval["result"]["isError"], false);
        let text = eval["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("fixed_scene_json"));
    }
}
