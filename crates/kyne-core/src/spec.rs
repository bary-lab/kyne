/// Compact AI-Native Kyne-Pipe DSL Specification (strictly < 1,000 tokens).
pub const KYNE_SPEC: &str = r#"# Kyne-Pipe DSL Spec
Declarative video script (or JSON Scene). `#` comments; `let k = val` defines `$k`; `include "f.kyne"` composes files.

## Global
- `canvas WxH @FPS dur=SEC [bg=FILL] [shutter=0..360] [samples=1..16]`
- `preset apple-dark|apple-light|linear|editorial|cinema`
- `grade [aces|agx|none] [exp=1] [contrast=1] [sat=1] [temp=0] [tint=0] [vig=0] [grain=0] [chroma=0] [bloom=INT:TH:AN] [letterbox=2.39] [lut=kodak|teal-orange|fuji|noir|"f.cube"] [lut_strength=1]`
- `cam [x=0] [y=0] [zoom=1] [rot=0] [shake=0]`

## Common Layer Props
`x y scale sx sy rot rx ry persp ax ay opacity z parent mask invert_mask t=S..E blur backdrop_blur blend=normal|add|screen|multiply|overlay|soft_light shadow=DX:DY:BLUR:HEX enter=KIND[:DUR] exit=KIND[:DUR]`
Enter/Exit: `fade|slide_up|slide_down|slide_left|slide_right|scale_pop|blur_in`.
FILL: `#RRGGBB[AA]`, `linear(DEG,#A,#B[,#C@0.5])`, `radial(#C,#E)`. STROKE: `#HEX:W`.

## Layers
- `rect ID w h r fill [stroke]` | `circle ID r fill [stroke] [arc_start=-90] [arc=360]` | `line ID x y x2 y2 stroke`
- `text ID "UTF-8/CJK" size [weight=100..900] [fill] [align=left|center|right] [tracking] [lh] [max_w] [mono] [tabular] [reveal] [stagger=char|word|mask] [karaoke] [highlight] [glow=R:#HEX]`
- `svg ID path="M.."|src="<svg>" w h [fill] [stroke] [trim=S..E] [tip_glow] [morph_to] [morph=0..1]`
- `lottie [ID] "anim.json" w h [loop=true] [speed=1]`
- `code_block|code_diff ID lang=rust|py|ts|go|sql|bash|json|yaml code=".."|src="f" w h [size=24] [title] [type_progress=0..1] [focus_lines="3..6"] [diff_lines="+2,-1"]`
- `poly ID sides=6 r [inner_r] [fill] [stroke] [trim=S..E] [tip_glow]`
- `image ID src="f.png" w h [r] [fit=cover|contain|stretch]`
- `seq ID dir="frames" [fps=30] [loop] [speed=1] w h [r] [fit]` | `video ID src="clip.mp4" [trim=S..E] [speed=1] [loop] w h [r] [fit]`
- `chart ID type=bar_race|line|area|donut|kpi w h [title] [unit] data="L:v0>v1:#HEX;.." [labels="a,b"]`
- `particles ID w h [count=48] [color] [min_r] [max_r] [speed] [seed]`
- `grid ID style=dots|lines|perspective w h [spacing] [thickness] [color] [fade] [scroll_x] [scroll_y]`
- `mesh ID w h colors=#1,#2,#3,#4 [speed] [scale] [seed]`
- `audio_viz ID style=bars|wave|ring w h [bars=32] [fill] [mirror] [gain]`
- `group ID` / `row ID [gap=20] [align]` / `col ID [gap=20]` (children set `parent=ID`)

## Animation, Transitions & Audio
- `anim ID.PROP FROM -> TO t=S..E [ease=linear|in_quad|out_quad|out_cubic|in_out_cubic|out_expo|out_back|in_out_sine|bezier(x1,y1,x2,y2)|spring(k,d,m)]`
  Props: `x,y,scale,sx,sy,rot,rx,ry,opacity,blur,reveal,karaoke,trim_start,trim_end,morph,type_progress,arc,zoom,shake,exp,bloom`.
- `react ID PROP [@]beat|bass|energy [min] [max] [smoothing=0.16] [t=S..E]`
- `transition crossfade|wipe-left|wipe-up|slide-left|zoom-in DURs at Ts` (or `trans ID type=.. t=S..E`)
- `audio ID [src="f.wav"|synth=sub_hit|whoosh|chime|click|pad|pulse|riser|arp] [t=0] [dur] [freq] [vol=-6db] [pan] [fade=IN:OUT] [lowpass] [highpass]`
- `subtitles "f.srt|.vtt|.json" [x] [y] [size] [style=pill|karaoke|cinema|boxed] [accent] [max_words=4] [font] [safe_margin]`

## Example
```kyne
canvas 1920x1080 @60 dur=5.0
preset apple-dark
rect card x=960 y=540 w=820 h=340 r=32 fill=#111827CC stroke=#FFFFFF22:1.5 backdrop_blur=24 enter=slide_up:0.7
text h1 "Kyne Engine" x=960 y=515 size=76 weight=700 fill=#F8FAFC tracking=-2 enter=scale_pop:0.6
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
