import {
  DEFAULT_PARAMS,
  availableEngineKinds,
  createEngine,
  type EngineKind,
  type SimParams,
  type Trajectory,
} from "@simularium-rs/engine";
import { TrajectoryCanvas } from "@simularium-rs/viewer";
import { useEffect, useMemo, useState } from "react";

const FIELDS: { key: keyof SimParams; label: string; step: number }[] = [
  { key: "agentCount", label: "Agents", step: 1 },
  { key: "frameCount", label: "Frames", step: 1 },
  { key: "timeStep", label: "Time step (s)", step: 0.05 },
  { key: "boxSize", label: "Box size", step: 10 },
  { key: "seed", label: "Seed", step: 1 },
];

interface Run {
  trajectory: Trajectory;
  engineLabel: string;
  milliseconds: number;
}

export function App() {
  // In a browser this is ["wasm"]; inside the desktop app it is ["native", "wasm"].
  const engineKinds = useMemo(availableEngineKinds, []);
  const [engineKind, setEngineKind] = useState<EngineKind>(engineKinds[0] ?? "wasm");
  const engine = useMemo(() => createEngine(engineKind), [engineKind]);

  // Form fields are kept as text, so a field can be empty while it is being
  // edited. They are turned into numbers when the form is submitted.
  const [fields, setFields] = useState(() => toText(DEFAULT_PARAMS));
  const [run, setRun] = useState<Run | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [coreVersion, setCoreVersion] = useState<string | null>(null);
  const [frameIndex, setFrameIndex] = useState(0);
  const [playing, setPlaying] = useState(true);

  // Ask the Rust core for its version: the smallest possible round trip.
  useEffect(() => {
    let cancelled = false;
    setCoreVersion(null);
    engine.coreVersion().then(
      (version) => !cancelled && setCoreVersion(version),
      (reason) => !cancelled && setError(String(reason)),
    );
    return () => {
      cancelled = true;
    };
  }, [engine]);

  async function generate() {
    const params = toParams(fields);
    if (typeof params === "string") {
      setError(params);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const started = performance.now();
      const trajectory = await engine.generateTrajectory(params);
      setRun({ trajectory, engineLabel: engine.label, milliseconds: performance.now() - started });
      setFrameIndex(0);
      setPlaying(true);
    } catch (reason) {
      // The message was written in Rust (SimError's Display impl).
      setError(`Rust said: ${reason instanceof Error ? reason.message : String(reason)}`);
    } finally {
      setBusy(false);
    }
  }

  // Playback: advance one frame roughly 30 times a second.
  const frameCount = run?.trajectory.frames.length ?? 0;
  useEffect(() => {
    if (!playing || frameCount < 2) return;
    const timer = setInterval(() => setFrameIndex((index) => (index + 1) % frameCount), 33);
    return () => clearInterval(timer);
  }, [playing, frameCount]);

  const frame = run?.trajectory.frames[frameIndex];

  return (
    <main>
      <header>
        <h1>Simularium RS</h1>
        <p>
          One Rust core, three build targets. This page is talking to{" "}
          <strong>simularium-core {coreVersion ?? "…"}</strong> through{" "}
          <strong>{engine.label}</strong>.
        </p>
      </header>

      <form
        className="controls"
        onSubmit={(event) => {
          event.preventDefault();
          void generate();
        }}
      >
        {engineKinds.length > 1 && (
          <label>
            Engine
            <select
              value={engineKind}
              onChange={(event) => setEngineKind(event.target.value as EngineKind)}
            >
              {engineKinds.map((kind) => (
                <option key={kind} value={kind}>
                  {createEngine(kind).label}
                </option>
              ))}
            </select>
          </label>
        )}
        {FIELDS.map(({ key, label, step }) => (
          <label key={key}>
            {label}
            <input
              type="number"
              step={step}
              value={fields[key]}
              onChange={(event) => setFields({ ...fields, [key]: event.target.value })}
            />
          </label>
        ))}
        <button type="submit" disabled={busy}>
          {busy ? "Generating…" : "Generate in Rust"}
        </button>
      </form>

      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}

      {run && frame ? (
        <section className="result">
          <TrajectoryCanvas info={run.trajectory.info} frame={frame} />
          <div className="playback">
            <button type="button" onClick={() => setPlaying(!playing)}>
              {playing ? "Pause" : "Play"}
            </button>
            <input
              type="range"
              aria-label="Frame"
              min={0}
              max={frameCount - 1}
              value={frameIndex}
              onChange={(event) => {
                setPlaying(false);
                setFrameIndex(event.target.valueAsNumber);
              }}
            />
            <span className="frame-label">
              frame {frameIndex + 1} / {frameCount}
            </span>
          </div>
          <p className="stats">
            {run.trajectory.info.agentCount} agents × {frameCount} frames generated by{" "}
            {run.engineLabel} in <strong>{run.milliseconds.toFixed(1)} ms</strong> (including the
            trip across the boundary).
          </p>
          <ul className="legend">
            {run.trajectory.info.agentTypes.map((type) => (
              <li key={type.id}>
                <span className="swatch" style={{ background: type.color }} />
                {type.name}
              </li>
            ))}
          </ul>
        </section>
      ) : (
        <p className="empty">Press “Generate in Rust” to run the simulation.</p>
      )}
    </main>
  );
}

type FieldText = Record<keyof SimParams, string>;

function toText(params: SimParams): FieldText {
  return {
    agentCount: String(params.agentCount),
    frameCount: String(params.frameCount),
    timeStep: String(params.timeStep),
    boxSize: String(params.boxSize),
    seed: String(params.seed),
  };
}

/**
 * Only checks what TypeScript must guarantee before calling Rust: that every
 * field is a number, and that the integer fields fit Rust's `u32`. The real
 * rules (ranges, limits) live in Rust's `SimParams::validate`, in one place.
 */
function toParams(fields: FieldText): SimParams | string {
  const integerFields: (keyof SimParams)[] = ["agentCount", "frameCount", "seed"];
  const params = { ...DEFAULT_PARAMS };
  for (const { key, label } of FIELDS) {
    const value = Number(fields[key]);
    if (fields[key].trim() === "" || !Number.isFinite(value)) {
      return `${label} needs a number.`;
    }
    if (integerFields.includes(key) && (!Number.isInteger(value) || value < 0 || value > 0xffffffff)) {
      return `${label} needs a whole number, zero or above.`;
    }
    params[key] = value;
  }
  return params;
}
