//! Zero-dependency embedded live hot-reload timeline studio server (`kyne studio <script.kyne>`).
//! Uses only Rust `std::net::TcpListener` — zero Chromium, zero Node, < 10 KiB binary overhead.

use kyne_core::{Scene, parse_scene_from_path};
use kyne_cpu::{evaluate_and_autofix, render_frame};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

struct StudioState {
    script_path: PathBuf,
    mtime_ms: u128,
    scene: Option<Scene>,
    parse_error: Option<String>,
    force_cpu: bool,
    #[cfg(feature = "gpu")]
    gpu: Option<kyne_gpu::GpuRenderer>,
}

impl StudioState {
    fn new(script_path: PathBuf, force_cpu: bool) -> Self {
        let mut s = Self {
            script_path,
            mtime_ms: 0,
            scene: None,
            parse_error: None,
            force_cpu,
            #[cfg(feature = "gpu")]
            gpu: None,
        };
        s.reload_if_changed();
        s
    }

    fn reload_if_changed(&mut self) {
        let mtime = file_mtime_ms(&self.script_path);
        if self.scene.is_some() && mtime == self.mtime_ms && self.parse_error.is_none() {
            return;
        }
        self.mtime_ms = mtime;
        match parse_scene_from_path(&self.script_path) {
            Ok(sc) => {
                self.scene = Some(sc);
                self.parse_error = None;
            }
            Err(e) => {
                self.parse_error = Some(e.to_string());
            }
        }
    }

    fn render_png_bytes(&mut self, frame_idx: u32, max_w: u32) -> Result<Vec<u8>, String> {
        self.reload_if_changed();
        let scene = self
            .scene
            .as_ref()
            .ok_or_else(|| self.parse_error.clone().unwrap_or_else(|| "no scene".into()))?;
        let fi = frame_idx.min(scene.total_frames().saturating_sub(1));

        #[cfg(feature = "gpu")]
        let fb = if !self.force_cpu {
            if self.gpu.is_none() {
                self.gpu = kyne_gpu::GpuRenderer::new(scene.canvas.width, scene.canvas.height).ok();
            }
            if let Some(ref mut g) = self.gpu {
                g.render_frame_fb(scene, fi)?
            } else {
                render_frame(scene, fi)
            }
        } else {
            render_frame(scene, fi)
        };
        #[cfg(not(feature = "gpu"))]
        let fb = {
            let _ = self.force_cpu;
            render_frame(scene, fi)
        };

        let out_fb = if max_w >= 64 && max_w < fb.width {
            let h = ((fb.height as f32 * (max_w as f32 / fb.width.max(1) as f32)).round() as u32)
                .max(32);
            fb.resize_bilinear(max_w, h)
        } else {
            fb
        };
        out_fb.encode_png_bytes()
    }

    fn meta_json(&mut self) -> String {
        self.reload_if_changed();
        if let Some(ref sc) = self.scene {
            let layers: Vec<_> = sc
                .layers
                .iter()
                .map(|l| {
                    serde_json::json!({
                        "id": l.id,
                        "start": l.start,
                        "end": l.end.unwrap_or(sc.canvas.duration),
                        "parent": l.parent,
                        "mask": l.mask,
                    })
                })
                .collect();
            serde_json::json!({
                "path": self.script_path.display().to_string(),
                "version": env!("CARGO_PKG_VERSION"),
                "mtime_ms": self.mtime_ms,
                "width": sc.canvas.width,
                "height": sc.canvas.height,
                "fps": sc.canvas.fps,
                "duration": sc.canvas.duration,
                "total_frames": sc.total_frames(),
                "layer_count": sc.layers.len(),
                "layers": layers,
                "parse_error": self.parse_error,
            })
            .to_string()
        } else {
            serde_json::json!({
                "path": self.script_path.display().to_string(),
                "version": env!("CARGO_PKG_VERSION"),
                "mtime_ms": self.mtime_ms,
                "parse_error": self.parse_error,
            })
            .to_string()
        }
    }

    fn eval_json(&mut self) -> String {
        self.reload_if_changed();
        if let Some(ref sc) = self.scene {
            let (report, _) = evaluate_and_autofix(sc, false);
            serde_json::to_string(&report).unwrap_or_else(|_| "{}".into())
        } else {
            serde_json::json!({
                "passed": false,
                "issues": [{ "code": "parse_error", "message": self.parse_error }],
            })
            .to_string()
        }
    }
}

pub fn run_studio(script_path: &Path, port: u16, force_cpu: bool) -> Result<(), String> {
    if !script_path.exists() {
        return Err(format!("script not found: {}", script_path.display()));
    }
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| format!("bind 127.0.0.1:{port}: {e}"))?;
    let local_port = listener
        .local_addr()
        .map_err(|e| format!("local_addr: {e}"))?
        .port();
    println!(
        "kyne studio listening on http://127.0.0.1:{local_port} (watching {})",
        script_path.display()
    );
    let _ = std::io::stdout().flush();

    let mut state = StudioState::new(script_path.to_path_buf(), force_cpu);
    for stream in listener.incoming().flatten() {
        handle_connection(stream, &mut state);
    }
    Ok(())
}

fn handle_connection(mut stream: TcpStream, state: &mut StudioState) {
    let mut reader = BufReader::new(&stream);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).is_err() || req_line.is_empty() {
        return;
    }
    // Drain headers
    let mut hdr = String::new();
    while reader.read_line(&mut hdr).is_ok() {
        if hdr.trim().is_empty() {
            break;
        }
        hdr.clear();
    }

    let target = req_line.split_whitespace().nth(1).unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    match path {
        "/" | "/index.html" => {
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8", STUDIO_HTML.as_bytes());
        }
        "/api/meta" => {
            let body = state.meta_json();
            write_response(&mut stream, "200 OK", "application/json", body.as_bytes());
        }
        "/api/eval" => {
            let body = state.eval_json();
            write_response(&mut stream, "200 OK", "application/json", body.as_bytes());
        }
        "/api/frame" => {
            let f = parse_query_u32(query, "f").unwrap_or(0);
            let w = parse_query_u32(query, "w").unwrap_or(960);
            match state.render_png_bytes(f, w) {
                Ok(png) => write_response(&mut stream, "200 OK", "image/png", &png),
                Err(e) => write_response(&mut stream, "500 Internal Server Error", "text/plain", e.as_bytes()),
            }
        }
        _ => {
            write_response(&mut stream, "404 Not Found", "text/plain", b"Not Found");
        }
    }
}

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn parse_query_u32(query: &str, key: &str) -> Option<u32> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return v.parse::<u32>().ok();
        }
    }
    None
}

fn file_mtime_ms(path: &Path) -> u128 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .and_then(|t| t.duration_since(UNIX_EPOCH).map_err(std::io::Error::other))
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

const STUDIO_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>kyne studio — Live GPU Timeline</title>
<style>
:root{--bg:#060913;--card:#0c1324;--border:#1e293b;--fg:#f8fafc;--muted:#94a3b8;--accent:#38bdf8;--ok:#34d399;--err:#f472b6}
*{box-sizing:border-box;margin:0;padding:0}
body{background:var(--bg);color:var(--fg);font:14px/1.45 -apple-system,BlinkMacSystemFont,Inter,sans-serif;height:100vh;display:grid;grid-template-rows:48px 1fr 78px;grid-template-columns:1fr 290px}
header{grid-column:1/3;display:flex;align-items:center;justify-content:space-between;padding:0 18px;border-bottom:1px solid var(--border);background:#090e1c}
.brand{font-weight:700;letter-spacing:-0.02em;display:flex;align-items:center;gap:10px}
.pill{font:600 11px/1 ui-monospace,monospace;padding:4px 9px;border-radius:99px;background:#1e293b;color:var(--accent)}
main{display:flex;align-items:center;justify-content:center;padding:18px;position:relative;overflow:hidden}
.stage{position:relative;max-width:100%;max-height:100%;box-shadow:0 24px 70px #000a;border-radius:10px;overflow:hidden;border:1px solid #ffffff1a}
.stage img{display:block;max-width:100%;max-height:calc(100vh - 165px);object-fit:contain}
.safe{position:absolute;inset:5%;border:1px dashed #38bdf888;pointer-events:none;display:none}
.safe.on{display:block}
aside{border-left:1px solid var(--border);background:var(--card);padding:14px;overflow:auto;display:flex;flex-direction:column;gap:12px}
h3{font:600 11px/1 ui-monospace,monospace;letter-spacing:.1em;color:var(--muted);text-transform:uppercase}
.list{display:flex;flex-direction:column;gap:6px;max-height:46vh;overflow:auto}
.item{background:#0f172a;border:1px solid #ffffff12;border-radius:8px;padding:7px 10px;font:12px/1.3 ui-monospace,monospace;display:flex;justify-content:space-between}
.eval-box{background:#090e1c;border:1px solid var(--border);border-radius:10px;padding:10px;font:12px/1.4 ui-monospace,monospace;white-space:pre-wrap}
footer{grid-column:1/3;border-top:1px solid var(--border);background:#090e1c;padding:10px 18px;display:flex;align-items:center;gap:14px}
button{background:#1e293b;color:var(--fg);border:1px solid #334155;border-radius:8px;padding:7px 12px;font-weight:600;cursor:pointer}
button:hover{border-color:var(--accent)}
button.primary{background:linear-gradient(90deg,#4f46e5,#0ea5e9);border:none}
input[type=range]{flex:1;accent-color:var(--accent)}
.tc{font:600 13px/1 ui-monospace,monospace;min-width:165px;text-align:right;color:var(--accent)}
</style>
</head>
<body>
<header>
  <div class="brand">kyne studio <span class="pill" id="metaBadge">loading…</span></div>
  <div style="display:flex;gap:8px">
    <button onclick="document.getElementById('safe').classList.toggle('on')">Safe Area</button>
    <button onclick="runEval()">Run Eval QC</button>
  </div>
</header>
<main>
  <div class="stage"><img id="preview" alt="frame"/><div class="safe" id="safe"></div></div>
</main>
<aside>
  <h3>Layers</h3>
  <div class="list" id="layers"></div>
  <h3>Eval QC</h3>
  <div class="eval-box" id="evalBox">Click "Run Eval QC" to audit black frames, clipping, A/V sync & WCAG contrast.</div>
</aside>
<footer>
  <button class="primary" id="playBtn" onclick="togglePlay()">Play</button>
  <button onclick="step(-1)">◀</button>
  <button onclick="step(1)">▶</button>
  <input id="scrub" type="range" min="0" max="1" value="0" oninput="seek(+this.value)"/>
  <div class="tc" id="tc">0 / 0 · 0.00s</div>
</footer>
<script>
let meta={total_frames:1,fps:60,mtime_ms:0},cur=0,playing=false,busy=false,timer=null;
const img=document.getElementById('preview'),scrub=document.getElementById('scrub'),tc=document.getElementById('tc');
async function loadMeta(force){
  const r=await fetch('/api/meta');const m=await r.json();
  const changed=m.mtime_ms!==meta.mtime_ms;meta=m;
  if(m.parse_error){document.getElementById('evalBox').textContent='Parse error: '+m.parse_error;return;}
  document.getElementById('metaBadge').textContent=`${m.width}x${m.height} @${m.fps}fps · ${m.duration}s · v${m.version}`;
  scrub.max=Math.max(0,m.total_frames-1);
  if(cur>=m.total_frames)cur=0;
  document.getElementById('layers').innerHTML=(m.layers||[]).map(l=>`<div class="item"><span>${l.id}</span><span style="color:#64748b">${l.start.toFixed(1)}–${l.end.toFixed(1)}s</span></div>`).join('');
  if(force||changed)await drawFrame(cur);
}
async function drawFrame(f){
  if(busy)return;busy=true;cur=Math.max(0,Math.min(f,(meta.total_frames||1)-1));
  scrub.value=cur;tc.textContent=`${cur} / ${(meta.total_frames||1)-1} · ${(cur/(meta.fps||60)).toFixed(2)}s`;
  const t0=performance.now();
  const res=await fetch(`/api/frame?f=${cur}&w=960&t=${meta.mtime_ms}`);
  if(res.ok){const b=await res.blob();const u=URL.createObjectURL(b);const old=img.src;img.src=u;if(old.startsWith('blob:'))URL.revokeObjectURL(old);}
  busy=false;
}
function seek(f){playing=false;document.getElementById('playBtn').textContent='Play';drawFrame(f);}
function step(d){seek(cur+d);}
function togglePlay(){
  playing=!playing;document.getElementById('playBtn').textContent=playing?'Pause':'Play';
  if(playing)tick();
}
async function tick(){
  if(!playing)return;
  await drawFrame((cur+2)%(meta.total_frames||1));
  setTimeout(tick,33);
}
async function runEval(){
  const r=await fetch('/api/eval');const j=await r.json();
  document.getElementById('evalBox').textContent=(j.passed?'PASSED ✓\n':'ISSUES FOUND:\n')+JSON.stringify(j,null,2);
}
window.addEventListener('keydown',e=>{if(e.code==='Space'){e.preventDefault();togglePlay();}else if(e.code==='ArrowRight')step(1);else if(e.code==='ArrowLeft')step(-1);});
loadMeta(true);setInterval(()=>loadMeta(false),650);
</script>
</body>
</html>
"#;
