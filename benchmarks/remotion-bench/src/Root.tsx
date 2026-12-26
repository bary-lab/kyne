import React from "react";
import { Composition } from "remotion";
import { BenchScene } from "./BenchScene";

export const RemotionRoot: React.FC = () => {
  return (
    <Composition
      id="BenchScene"
      component={BenchScene}
      durationInFrames={180}
      fps={60}
      width={1920}
      height={1080}
    />
  );
};
