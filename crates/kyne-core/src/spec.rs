/// Compact AI-Native Kyne-Pipe DSL Specification (strictly < 1,000 tokens).
pub const KYNE_SPEC: &str = r#"# Kyne-Pipe DSL Spec (AI-Native Video & Motion Engine)
Line-based declarative video script (or equivalent JSON Scene). `#` comments; `let k = val` defines `$k` vars; `include "f.kyne"` composes files.

## Global
- `canvas WxH @FPS dur=SEC [bg=FILL] [shutter=0..360] [samples=1..16]`
- `preset apple-dark|apple-light|linear|editorial|cinema`
- `grade [aces|agx|none] [exp=1.0] [contrast=1.0] [sat=1.0] [temp=0] [tint=0] [vig=0] [grain=0] [chroma=0] [bloom=INT:THRESH:ANAM] [letterbox=2.39] [lut=kodak|teal-orange|fuji|noir|"f.cube"] [lut_strength=1.0]`
- `cam [x=0] [y=0] [zoom=1.0] [rot=0] [shake=0]`

## Common Layer Props
`x=PX y=PX scale=1 sx=1 sy=1 rot=DEG rx=DEG ry=DEG [persp=1200] ax=0.5 ay=0.5 opacity=0..1 z=INT parent=ID mask=ID [invert_mask=true] t=S..E blur=PX backdrop_blur=PX blend=normal|add|screen|multiply|overlay|soft_light shadow=DX:DY:BLUR:HEX enter=KIND[:DUR] exit=KIND[:DUR]`
Enter/Exit kinds: `fade|slide_up|slide_down|slide_left|slide_right|scale_pop|blur_in`.
FILL: `#RRGGBB[AA]`, `linear(DEG,#A,#B[,#C@0.5])`, `radial(#CENTER,#EDGE)`.
STROKE: `#HEX:WIDTH`.

## Layers
- `rect ID w=PX h=PX r=RADIUS fill=FILL [stroke=STROKE]`
- `circle ID r=RADIUS fill=FILL [stroke=STROKE] [arc_start=-90] [arc=360]`
- `line ID x=X1 y=Y1 x2=X2 y2=Y2 stroke=STROKE`
- `text ID "UTF-8/CJK" size=PX [weight=100..900] [fill=FILL] [align=left|center|right] [tracking=PX] [lh=1.25] [max_w=PX] [mono=true] [tabular=true] [reveal=0..1] [stagger=char|word|mask] [karaoke=0..1] [highlight=FILL] [glow=R:#HEX]`
- `svg ID path="M..."|src="<svg>..." w=PX h=PX [fill=FILL] [stroke=STROKE] [trim=S..E] [tip_glow=true] [morph_to="M..."] [morph=0..1]`
- `lottie [ID] "anim.json" w=PX h=PX [loop=true] [speed=1]`
- `poly ID sides=6 r=PX [inner_r=PX] [fill=FILL] [stroke=STROKE] [trim=S..E] [tip_glow=true]`
- `image ID src="file.png" w=PX h=PX [r=0] [fit=cover|contain|stretch]`
- `seq ID dir="bary_frames" [fps=30] [loop=true] [speed=1] w=PX h=PX [r=0] [fit=cover|contain]`
- `video ID src="clip.mp4" [trim=S..E] [speed=1] [loop=true] w=PX h=PX [r=0] [fit=cover|contain]`
- `chart ID type=bar_race|line|area|donut|kpi w=PX h=PX [title=".."] [unit=".."] data="Label:v0>v1>v2:#HEX;..." [labels="2022,2023,2024"]`
- `particles ID w=PX h=PX [count=48] [color=#HEX] [min_r=2] [max_r=10] [speed=28] [seed=42]`
- `grid ID style=dots|lines|perspective w=PX h=PX [spacing=48] [thickness=1.5] [color=#HEX] [fade=0.8] [scroll_x=0] [scroll_y=0]`
- `mesh ID w=PX h=PX colors=#C1,#C2,#C3,#C4 [speed=0.6] [scale=1.0] [seed=1]`
- `audio_viz ID style=bars|wave|ring w=PX h=PX [bars=32] [fill=FILL] [mirror=true] [gain=1.5]`
- `group ID` / `row ID [gap=20] [align=start|center|end]` / `col ID [gap=20]` (children set `parent=ID`)

## Animation, Transitions & Audio
- `anim ID.PROP FROM -> TO t=S..E [ease=linear|in_quad|out_quad|out_cubic|in_out_cubic|out_expo|out_back|in_out_sine|bezier(x1,y1,x2,y2)|spring(stiff,damp,mass)]`
  Props: `x,y,scale,sx,sy,rot,rx,ry,opacity,blur,reveal,karaoke,trim_start,trim_end,morph,arc,zoom,shake,exp,bloom`.
- `react ID PROP beat|bass|energy [min=A] [max=B] [smoothing=0.16] [t=S..E]` (also `@beat|@bass|@energy`)
- `trans ID type=dissolve|wipe_left|wipe_right|wipe_up|slide_left|zoom_blur|radial|glitch t=S..E [layer=ID]`
- `audio ID [src="f.wav"|synth=sub_hit|whoosh|chime|click|pad|pulse|riser|arp] [t=0] [dur=SEC] [freq=220] [vol=-6db] [pan=0] [fade=IN:OUT] [lowpass=HZ] [highpass=HZ]`
- `subtitles "f.srt|.vtt|.json" [x=PX] [y=PX] [size=PX] [style=pill|karaoke|cinema|boxed] [accent=#HEX] [max_words=4] [font=PATH] [safe_margin=PX]`

## Example
```kyne
canvas 1920x1080 @60 dur=5.0
preset apple-dark
rect card x=960 y=540 w=820 h=340 r=32 fill=#111827CC stroke=#FFFFFF22:1.5 backdrop_blur=24 enter=slide_up:0.7
text h1 "Kyne 2.0 极速引擎" x=960 y=515 size=76 weight=700 fill=#F8FAFC tracking=-2 enter=scale_pop:0.6
anim card.scale 0.96 -> 1.0 t=0.0..1.2 ease=spring(180,18,1)
audio hit synth=sub_hit t=0.15 vol=-5db
```
"#;

/// Conservative BPE-like token estimate (~3.5 chars/token or word+punct count).
pub fn estimate_tokens(text: &str) -> usize {
    let char_est = text.chars().count().div_ceil(4);
    let word_est = text
        .split(|c: char| c.is_whitespace() || matches!(c, '|' | '=' | ',' | '(' | ')' | '[' | ']'))
        .filter(|s| !s.is_empty())
        .count();
    char_est.max(word_est)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_stays_under_1000_tokens() {
        let est = estimate_tokens(KYNE_SPEC);
        assert!(
            est < 1000,
            "KYNE_SPEC token estimate ({est}) exceeded 1000-token budget"
        );
    }
}
