import { useEffect, useRef } from "react";
// Type-only import: the viewer knows the *shape* of the data but has no
// runtime dependency on how it was produced.
import type { TrajectoryInfo } from "@simularium-rs/engine";

export interface TrajectoryCanvasProps {
  info: TrajectoryInfo;
  /** One packed frame: `[id, typeId, x, y, z, radius, ...]`. */
  frame: Float32Array;
  /** Width and height in CSS pixels. */
  size?: number;
}

/**
 * Draws one frame on a 2D canvas, looking down the z axis with a little fake
 * perspective (near agents larger and brighter). This stands in for the real
 * three.js simularium-viewer until that is ported into this package.
 */
export function TrajectoryCanvas({ info, frame, size = 520 }: TrajectoryCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    const context = canvas?.getContext("2d");
    if (!canvas || !context) return;

    // Render at the screen's real pixel density so circles stay crisp.
    const pixelRatio = window.devicePixelRatio || 1;
    canvas.width = size * pixelRatio;
    canvas.height = size * pixelRatio;
    context.setTransform(pixelRatio, 0, 0, pixelRatio, 0, 0);
    context.clearRect(0, 0, size, size);

    const colorByType = new Map(info.agentTypes.map((type) => [type.id, type.color]));
    const half = info.boxSize / 2;
    const margin = 24;
    const scale = (size - 2 * margin) / info.boxSize;

    // The bounding box, seen from the front.
    context.strokeStyle = "rgba(255, 255, 255, 0.25)";
    context.strokeRect(margin, margin, size - 2 * margin, size - 2 * margin);

    // Unpack the flat array into agents, then draw far-to-near so nearer
    // agents overlap the ones behind them.
    const agents = [];
    for (let offset = 0; offset + info.stride <= frame.length; offset += info.stride) {
      agents.push({
        typeId: frame[offset + 1] ?? 0,
        x: frame[offset + 2] ?? 0,
        y: frame[offset + 3] ?? 0,
        z: frame[offset + 4] ?? 0,
        radius: frame[offset + 5] ?? 1,
      });
    }
    agents.sort((a, b) => a.z - b.z);

    for (const agent of agents) {
      const depth = (agent.z + half) / info.boxSize; // 0 = far wall, 1 = near wall
      const perspective = 0.6 + 0.4 * depth;
      const centerX = size / 2 + agent.x * scale * perspective;
      const centerY = size / 2 - agent.y * scale * perspective; // canvas y points down
      context.globalAlpha = 0.35 + 0.65 * depth;
      context.fillStyle = colorByType.get(agent.typeId) ?? "#ffffff";
      context.beginPath();
      context.arc(centerX, centerY, Math.max(1, agent.radius * scale * perspective), 0, 2 * Math.PI);
      context.fill();
    }
    context.globalAlpha = 1;
  }, [info, frame, size]);

  return (
    <canvas
      ref={canvasRef}
      role="img"
      aria-label={`Trajectory frame showing ${info.agentCount} agents`}
      style={{ width: size, height: size, maxWidth: "100%", aspectRatio: "1" }}
    />
  );
}
