import React, { useEffect, useMemo, useState } from "react";
import {
    availableEngineKinds,
    createEngine,
    type ConversionRequest,
    type ConversionResult,
    type EngineDescription,
    type EngineKind,
    type InputFile,
    type OptionDescription,
    type OutputFile,
    type OutputFormat,
} from "@simularium-rs/engine";

interface ConvertPanelProps {
    /** Called when the user wants to see a converted file. */
    onOpenInViewer: (file: OutputFile) => void;
    /** A problem the viewer reported while opening the last file. */
    openError: string | null;
}

const DISPLAY_DATA_EXAMPLE = `{
  "raw type name": {
    "name": "Display name",
    "displayType": "SPHERE",
    "radius": 1.0,
    "color": "#ff9900"
  }
}`;

/**
 * The simulariumio GUI: pick a simulation engine, give it that engine's
 * output files, and Rust turns them into a .simularium file, either as
 * WebAssembly in a Web Worker or (in the desktop app) as native code.
 *
 * The form is generated from what Rust reports (`engine.listEngines()`), so
 * a converter added on the Rust side shows up here without any change.
 */
export default function ConvertPanel({
    onOpenInViewer,
    openError,
}: ConvertPanelProps): React.JSX.Element {
    // Where the Rust code runs. A browser offers only "wasm".
    const engineKinds = useMemo(availableEngineKinds, []);
    const [engineKind, setEngineKind] = useState<EngineKind>(engineKinds[0] ?? "wasm");
    const engine = useMemo(() => createEngine(engineKind), [engineKind]);
    useEffect(() => () => engine.dispose(), [engine]);

    const [coreVersion, setCoreVersion] = useState<string | null>(null);
    const [simEngines, setSimEngines] = useState<EngineDescription[]>([]);
    const [simEngineId, setSimEngineId] = useState("");
    const [loadError, setLoadError] = useState<string | null>(null);

    // Form state. Text fields stay text until submit so they can be empty.
    const [files, setFiles] = useState<Record<string, File[]>>({});
    const [options, setOptions] = useState<Record<string, string>>({});
    const [title, setTitle] = useState("");
    const [boxSize, setBoxSize] = useState({ x: "", y: "", z: "" });
    const [timeUnit, setTimeUnit] = useState("");
    const [spatialUnit, setSpatialUnit] = useState("");
    const [displayData, setDisplayData] = useState("");
    const [format, setFormat] = useState<OutputFormat>("binary");

    const [busy, setBusy] = useState(false);
    const [progress, setProgress] = useState(0);
    const [error, setError] = useState<string | null>(null);
    const [result, setResult] = useState<(ConversionResult & { engineLabel: string }) | null>(null);

    // Ask Rust what it can convert.
    useEffect(() => {
        let cancelled = false;
        setLoadError(null);
        setCoreVersion(null);
        Promise.all([engine.coreVersion(), engine.listEngines()]).then(
            ([version, list]) => {
                if (cancelled) return;
                setCoreVersion(version);
                setSimEngines(list);
                setSimEngineId((current) =>
                    list.some((e) => e.id === current) ? current : (list[0]?.id ?? "")
                );
            },
            (reason) => !cancelled && setLoadError(messageOf(reason))
        );
        return () => {
            cancelled = true;
        };
    }, [engine]);

    const simEngine = simEngines.find((e) => e.id === simEngineId);

    // A different simulation engine has different inputs and options.
    useEffect(() => {
        setFiles({});
        setOptions({});
        setResult(null);
        setError(null);
    }, [simEngineId]);

    async function convert(event: React.FormEvent) {
        event.preventDefault();
        if (!simEngine) return;
        setError(null);
        setResult(null);

        let request: ConversionRequest;
        let inputs: InputFile[];
        try {
            request = buildRequest(simEngine);
            inputs = await readInputs(simEngine);
        } catch (reason) {
            setError(messageOf(reason));
            return;
        }

        setBusy(true);
        setProgress(0);
        try {
            const converted = await engine.convert(request, inputs, setProgress);
            setResult({ ...converted, engineLabel: engine.label });
        } catch (reason) {
            // The message was written in Rust.
            setError(`Rust said: ${messageOf(reason)}`);
        } finally {
            setBusy(false);
        }
    }

    /** Turns the form into the request Rust expects. Throws on bad input. */
    function buildRequest(description: EngineDescription): ConversionRequest {
        const request: ConversionRequest = {
            engine: description.id,
            output: format,
            outputName: outputBaseName(description),
        };

        const optionValues: Record<string, boolean | number | string> = {};
        for (const option of description.options) {
            const text = options[option.key];
            if (text === undefined || text.trim() === "") continue; // Rust applies the default
            optionValues[option.key] = parseOption(option, text);
        }
        if (Object.keys(optionValues).length > 0) request.options = optionValues;

        const metaData: Record<string, unknown> = {};
        if (title.trim()) metaData.trajectoryTitle = title.trim();
        const sizeGiven = [boxSize.x, boxSize.y, boxSize.z].filter((v) => v.trim() !== "");
        if (sizeGiven.length > 0) {
            const size = {
                x: Number(boxSize.x),
                y: Number(boxSize.y),
                z: Number(boxSize.z),
            };
            if (sizeGiven.length < 3 || Object.values(size).some((v) => !(v > 0))) {
                throw new Error("Box size needs three numbers greater than 0, or leave all three empty.");
            }
            metaData.size = size;
        }
        if (Object.keys(metaData).length > 0) request.metaData = metaData as never;

        if (timeUnit.trim()) request.timeUnits = { name: timeUnit.trim(), magnitude: 1 };
        if (spatialUnit.trim()) request.spatialUnits = { name: spatialUnit.trim(), magnitude: 1 };

        if (displayData.trim()) {
            let parsed: unknown;
            try {
                parsed = JSON.parse(displayData);
            } catch (reason) {
                throw new Error(`Display data is not valid JSON: ${messageOf(reason)}`);
            }
            if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
                throw new Error("Display data should be a JSON object keyed by raw type name.");
            }
            request.displayData = parsed as never;
        }
        return request;
    }

    /** Single-file engines name the output after the input; others after the engine. */
    function outputBaseName(description: EngineDescription): string {
        const first = description.inputFiles[0];
        const chosen = first ? (files[first.key] ?? []) : [];
        return (!first?.multiple && baseName(chosen[0]?.name)) || description.id;
    }

    async function readInputs(description: EngineDescription): Promise<InputFile[]> {
        const inputs: InputFile[] = [];
        for (const spec of description.inputFiles) {
            const chosen = files[spec.key] ?? [];
            if (chosen.length === 0) {
                if (spec.required) throw new Error(`Choose ${spec.multiple ? "the files" : "a file"} for "${spec.key}".`);
                continue;
            }
            for (const file of chosen) {
                inputs.push({
                    key: spec.key,
                    name: file.name,
                    bytes: new Uint8Array(await file.arrayBuffer()),
                });
            }
        }
        if (inputs.length === 0) throw new Error("Choose at least one input file.");
        return inputs;
    }

    function download(file: OutputFile) {
        const url = URL.createObjectURL(new Blob([file.bytes as BlobPart]));
        const link = document.createElement("a");
        link.href = url;
        link.download = file.name;
        link.click();
        URL.revokeObjectURL(url);
    }

    return (
        <div className="convert-panel">
            <form className="column" onSubmit={convert}>
                <h1>Convert to .simularium</h1>
                <p className="lede">
                    Runs the Rust port of simulariumio
                    {coreVersion ? ` (simularium-core ${coreVersion})` : ""} on your
                    machine. Files are not uploaded anywhere.
                </p>

                {loadError && (
                    <p className="error" role="alert">
                        Could not start the conversion engine: {loadError}
                    </p>
                )}

                <fieldset>
                    <legend>Simulation</legend>
                    <div className="row">
                        <div className="field">
                            <label htmlFor="sim-engine">Simulation engine</label>
                            <select
                                id="sim-engine"
                                value={simEngineId}
                                onChange={(e) => setSimEngineId(e.target.value)}
                            >
                                {simEngines.map((e) => (
                                    <option key={e.id} value={e.id}>
                                        {e.name}
                                    </option>
                                ))}
                            </select>
                        </div>
                        {engineKinds.length > 1 && (
                            <div className="field">
                                <label htmlFor="rust-engine">Run the conversion with</label>
                                <select
                                    id="rust-engine"
                                    value={engineKind}
                                    onChange={(e) => setEngineKind(e.target.value as EngineKind)}
                                >
                                    <option value="native">Native Rust (Tauri)</option>
                                    <option value="wasm">WebAssembly (Web Worker)</option>
                                </select>
                            </div>
                        )}
                    </div>
                    {simEngine && (
                        <p className="hint">
                            {simEngine.description}{" "}
                            {simEngine.url && (
                                <a href={simEngine.url} target="_blank" rel="noreferrer">
                                    About {simEngine.name}
                                </a>
                            )}
                        </p>
                    )}
                </fieldset>

                {simEngine && (
                    <fieldset>
                        <legend>Input files</legend>
                        {simEngine.inputFiles.map((spec) => (
                            <div className="field" key={`${simEngine.id}-${spec.key}`}>
                                <label htmlFor={`file-${spec.key}`}>
                                    {humanize(spec.key)}
                                    {spec.required ? "" : " (optional)"}
                                </label>
                                <input
                                    id={`file-${spec.key}`}
                                    type="file"
                                    accept={spec.extensions.map((ext) => `.${ext}`).join(",") || undefined}
                                    multiple={spec.multiple}
                                    aria-describedby={`file-hint-${spec.key}`}
                                    onChange={(e) =>
                                        setFiles({ ...files, [spec.key]: Array.from(e.target.files ?? []) })
                                    }
                                />
                                <span className="hint" id={`file-hint-${spec.key}`}>
                                    {spec.description}
                                    {spec.multiple
                                        ? ` Select all of them at once (${(files[spec.key] ?? []).length} chosen).`
                                        : ""}
                                </span>
                            </div>
                        ))}
                    </fieldset>
                )}

                {simEngine && simEngine.options.length > 0 && (
                    <fieldset>
                        <legend>{simEngine.name} options</legend>
                        {simEngine.options.map((option) => (
                            <OptionField
                                key={`${simEngine.id}-${option.key}`}
                                option={option}
                                value={options[option.key]}
                                onChange={(value) => setOptions({ ...options, [option.key]: value })}
                            />
                        ))}
                    </fieldset>
                )}

                <fieldset>
                    <legend>Trajectory details (all optional)</legend>
                    <div className="field">
                        <label htmlFor="title">Title</label>
                        <input id="title" type="text" value={title} onChange={(e) => setTitle(e.target.value)} />
                    </div>
                    <div className="field">
                        <span className="label" id="box-label">
                            Box size
                        </span>
                        <div className="row" role="group" aria-labelledby="box-label">
                            {(["x", "y", "z"] as const).map((axis) => (
                                <div className="field" key={axis}>
                                    <input
                                        type="number"
                                        step="any"
                                        min="0"
                                        aria-label={`Box size ${axis}`}
                                        placeholder={axis}
                                        value={boxSize[axis]}
                                        onChange={(e) => setBoxSize({ ...boxSize, [axis]: e.target.value })}
                                    />
                                </div>
                            ))}
                        </div>
                        <span className="hint">Leave empty to use the size found in the data, or 100.</span>
                    </div>
                    <div className="row" style={{ marginTop: 10 }}>
                        <div className="field">
                            <label htmlFor="time-unit">Time unit</label>
                            <input
                                id="time-unit"
                                type="text"
                                placeholder="engine default, e.g. s"
                                value={timeUnit}
                                onChange={(e) => setTimeUnit(e.target.value)}
                            />
                        </div>
                        <div className="field">
                            <label htmlFor="spatial-unit">Spatial unit</label>
                            <input
                                id="spatial-unit"
                                type="text"
                                placeholder="engine default, e.g. nm"
                                value={spatialUnit}
                                onChange={(e) => setSpatialUnit(e.target.value)}
                            />
                        </div>
                    </div>
                    <div className="field">
                        <label htmlFor="display-data">Display data (JSON)</label>
                        <textarea
                            id="display-data"
                            spellCheck={false}
                            placeholder={DISPLAY_DATA_EXAMPLE}
                            value={displayData}
                            onChange={(e) => setDisplayData(e.target.value)}
                        />
                        <span className="hint">
                            How to draw each agent type, keyed by the name the simulation engine uses.
                            Display types: SPHERE, FIBER, PDB, OBJ, SPHERE_GROUP.
                        </span>
                    </div>
                </fieldset>

                <fieldset>
                    <legend>Output format</legend>
                    <div className="choices">
                        <label>
                            <input
                                type="radio"
                                name="format"
                                checked={format === "binary"}
                                onChange={() => setFormat("binary")}
                            />{" "}
                            Binary (smaller, loads faster)
                        </label>
                        <label>
                            <input
                                type="radio"
                                name="format"
                                checked={format === "json"}
                                onChange={() => setFormat("json")}
                            />{" "}
                            JSON (readable)
                        </label>
                    </div>
                </fieldset>

                <div className="actions">
                    <button type="submit" disabled={busy || !simEngine}>
                        {busy ? "Converting…" : "Convert"}
                    </button>
                    {busy && (
                        <progress value={progress} max={1} aria-label="Conversion progress">
                            {Math.round(progress * 100)}%
                        </progress>
                    )}
                </div>

                {error && (
                    <p className="error" role="alert">
                        {error}
                    </p>
                )}

                {result && (
                    <section className="result" aria-live="polite">
                        <h2>Converted</h2>
                        <dl>
                            <dt>Frames</dt>
                            <dd>{result.summary.trajectory.frameCount}</dd>
                            <dt>Agents</dt>
                            <dd>up to {result.summary.trajectory.maxAgents} per frame</dd>
                            <dt>Agent types</dt>
                            <dd>{result.summary.trajectory.agentTypes.join(", ") || "none"}</dd>
                            <dt>Time</dt>
                            <dd>
                                {formatNumber(result.summary.trajectory.startTime)} to{" "}
                                {formatNumber(result.summary.trajectory.endTime)}{" "}
                                {result.summary.trajectory.timeUnit}
                            </dd>
                            <dt>Size</dt>
                            <dd>
                                {formatBytes(result.summary.outputBytes)} ({result.summary.format})
                            </dd>
                            <dt>Took</dt>
                            <dd>
                                {result.milliseconds.toFixed(1)} ms with {result.engineLabel}
                            </dd>
                        </dl>
                        {result.files.map((file, index) => (
                            <div className="actions" key={file.name} style={{ marginTop: index ? 8 : 0 }}>
                                <button type="button" onClick={() => onOpenInViewer(file)}>
                                    Open in viewer
                                </button>
                                <button type="button" className="secondary" onClick={() => download(file)}>
                                    Download {file.name}
                                </button>
                            </div>
                        ))}
                        {openError && (
                            <p className="error" role="alert">
                                The viewer could not open the file: {openError}
                            </p>
                        )}
                    </section>
                )}
            </form>
        </div>
    );
}

/** One engine option. Rust describes the default as JSON text, which tells
 *  us whether to show a checkbox, a number field or a text field. */
function OptionField(props: {
    option: OptionDescription;
    value: string | undefined;
    onChange: (value: string) => void;
}): React.JSX.Element {
    const { option, value, onChange } = props;
    const id = `option-${option.key}`;
    const kind = optionKind(option);

    if (kind === "boolean") {
        return (
            <label className="check" htmlFor={id}>
                <input
                    id={id}
                    type="checkbox"
                    checked={(value ?? option.default) === "true"}
                    onChange={(e) => onChange(String(e.target.checked))}
                />
                <span>
                    {humanize(option.key)}
                    <span className="hint"> {option.description}</span>
                </span>
            </label>
        );
    }
    return (
        <div className="field">
            <label htmlFor={id}>{humanize(option.key)}</label>
            <input
                id={id}
                aria-describedby={`${id}-hint`}
                type={kind === "number" ? "number" : "text"}
                step="any"
                placeholder={`default: ${option.default}`}
                value={value ?? ""}
                onChange={(e) => onChange(e.target.value)}
            />
            <span className="hint" id={`${id}-hint`}>
                {option.description}
            </span>
        </div>
    );
}

/** "nth_timestep_to_read" -> "Nth timestep to read" */
function humanize(key: string): string {
    const words = key.replace(/_/g, " ");
    return words.charAt(0).toUpperCase() + words.slice(1);
}

function optionKind(option: OptionDescription): "boolean" | "number" | "other" {
    if (option.default === "true" || option.default === "false") return "boolean";
    if (option.default.trim() !== "" && Number.isFinite(Number(option.default))) return "number";
    return "other";
}

function parseOption(option: OptionDescription, text: string): boolean | number | string {
    switch (optionKind(option)) {
        case "boolean":
            return text === "true";
        case "number": {
            const value = Number(text);
            if (!Number.isFinite(value)) throw new Error(`"${option.key}" needs a number.`);
            return value;
        }
        default:
            // Accept JSON (lists, objects, quoted text); anything else is plain text.
            try {
                return JSON.parse(text);
            } catch {
                return text;
            }
    }
}

function baseName(fileName: string | undefined): string {
    return (fileName ?? "").replace(/\.[^.]*$/, "");
}

function messageOf(reason: unknown): string {
    return reason instanceof Error ? reason.message : String(reason);
}

function formatNumber(value: number): string {
    return Number(value.toPrecision(6)).toString();
}

function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} bytes`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
