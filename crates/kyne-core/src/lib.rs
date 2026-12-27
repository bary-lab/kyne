pub mod code;
pub mod color;
pub mod dsl;
pub mod lottie;
pub mod lut;
pub mod motion;
pub mod scene;
pub mod spec;
pub mod subtitles;

pub use code::{
    CodeLanguage, CodeToken, DiffMark, HighlightedLine, TokenKind, count_code_chars,
    highlight_code, parse_diff_spec, parse_line_ranges, tokenize_line,
};
pub use color::{
    BlendMode, Fill, GradientStop, LinearRgba, Rgba8, linear_to_srgb, linear_to_srgb_u8,
    srgb_to_linear, srgb_u8_to_linear,
};
pub use dsl::{ParseError, parse_scene, parse_scene_from_path, serialize_scene};
pub use lottie::{
    LottieAnimation, LottieBezierData, LottieDrawItem, LottieGeometry, load_cached_lottie,
    parse_lottie_json,
};
pub use lut::{Lut3D, load_cached_lut, parse_cube_lut};
pub use motion::{
    Affine2D, EvaluatedFrame, EvaluatedLayer, eval_cubic_bezier, eval_easing,
    eval_spring_analytical, evaluate_scene, evaluate_scene_with_audio,
};
pub use scene::{
    AnimTrack, AudioReactSource, AudioReactTrack, AudioSynthKind, AudioTrack, AudioVizStyle,
    CameraConfig, CanvasConfig, ChartKind, ChartSeries, Easing, EnterExit, FitMode, GradeConfig,
    GridStyle, Layer, LayerKind, ParticlesConfig, Scene, Shadow, StackAlign, StackDir, Stroke,
    TextAlign, TextStagger, ToneMap, Transform2D, Transition, TransitionKind,
};
pub use spec::KYNE_SPEC;
pub use subtitles::{
    CaptionChunk, SubtitleConfig, SubtitleCue, SubtitleStyle, SubtitleWord, chunk_subtitles,
    parse_subtitles, synthesize_subtitle_layers,
};
