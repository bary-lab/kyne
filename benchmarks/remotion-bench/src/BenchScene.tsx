import React from "react";
import { AbsoluteFill, interpolate, useCurrentFrame, useVideoConfig } from "remotion";

export const BenchScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps, durationInFrames } = useVideoConfig();
  const t = frame / fps;
  const dur = durationInFrames / fps;

  const gx1 = 480 + 440 * 0.5 * (1 - Math.cos((Math.PI * t) / dur));
  const gx2 = 1440 - 400 * 0.5 * (1 - Math.cos((Math.PI * t) / dur));
  const enterOpacity = interpolate(t, [0, 0.55], [0, 1], { extrapolateRight: "clamp" });
  const enterScale = interpolate(t, [0, 0.55], [0.92, 1.0], { extrapolateRight: "clamp" });
  const progressPct = interpolate(t, [0, dur], [2, 100], { extrapolateRight: "clamp" });

  return (
    <AbsoluteFill
      style={{
        background: "radial-gradient(circle at 50% 50%, #0F172A 0%, #04060C 100%)",
        fontFamily: "-apple-system, BlinkMacSystemFont, 'Helvetica Neue', sans-serif",
        overflow: "hidden",
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <div
        style={{
          position: "absolute",
          left: gx1 - 520,
          top: 320 - 520,
          width: 1040,
          height: 1040,
          borderRadius: "50%",
          background: "radial-gradient(circle, rgba(99,102,241,0.28) 0%, rgba(4,6,12,0) 70%)",
        }}
      />
      <div
        style={{
          position: "absolute",
          left: gx2 - 520,
          top: 760 - 520,
          width: 1040,
          height: 1040,
          borderRadius: "50%",
          background: "radial-gradient(circle, rgba(14,165,233,0.24) 0%, rgba(4,6,12,0) 70%)",
        }}
      />
      <div
        style={{
          width: 1220,
          height: 520,
          borderRadius: 32,
          backgroundColor: "rgba(11, 17, 36, 0.85)",
          border: "1.8px solid rgba(129, 140, 248, 0.4)",
          backdropFilter: "blur(16px)",
          boxShadow: "0 24px 60px rgba(0,0,0,0.65)",
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          opacity: enterOpacity,
          transform: `scale(${enterScale})`,
          padding: 40,
        }}
      >
        <div
          style={{
            padding: "11px 28px",
            borderRadius: 22,
            backgroundColor: "rgba(99,102,241,0.16)",
            border: "1.2px solid rgba(129,140,248,0.55)",
            color: "#C7D2FE",
            fontSize: 16,
            fontWeight: 600,
            letterSpacing: 1.4,
            fontFamily: "Menlo, monospace",
            marginBottom: 42,
          }}
        >
          SAME-MACHINE 1080P60 A/B BENCH
        </div>
        <div
          style={{
            fontSize: 74,
            fontWeight: 700,
            letterSpacing: -2.0,
            background: "linear-gradient(180deg, #FFFFFF 0%, #C7D2FE 100%)",
            WebkitBackgroundClip: "text",
            WebkitTextFillColor: "transparent",
            marginBottom: 18,
          }}
        >
          Programmatic Video at 60fps
        </div>
        <div style={{ fontSize: 28, fontWeight: 500, color: "#94A3B8", marginBottom: 68 }}>
          Remotion 4 · Node.js + React + Headless Chromium
        </div>
        <div
          style={{
            width: 940,
            height: 18,
            borderRadius: 9,
            backgroundColor: "#1E293B",
            overflow: "hidden",
          }}
        >
          <div
            style={{
              width: `${progressPct}%`,
              height: "100%",
              borderRadius: 9,
              background: "linear-gradient(90deg, #6366F1 0%, #38BDF8 100%)",
            }}
          />
        </div>
      </div>
    </AbsoluteFill>
  );
};
