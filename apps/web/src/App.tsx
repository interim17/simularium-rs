import React, { useEffect, useRef, useState } from "react";
import type { OutputFile } from "@simularium-rs/engine";
import { loadSimulariumFile } from "@simularium-rs/viewer";

import ConvertPanel from "./Components/ConvertPanel";
import Viewer from "./Viewer";
import "./app.css";

type Tab = "viewer" | "convert";

const TABS: { id: Tab; label: string }[] = [
    { id: "viewer", label: "Viewer" },
    { id: "convert", label: "Convert" },
];

/**
 * The shell around the upstream test bed: a tab bar with the viewer and the
 * Rust-powered converter. Both panels stay mounted (the inactive one is only
 * hidden) so the viewer keeps its WebGL state and the form keeps its inputs.
 */
export default function App(): React.JSX.Element {
    const [tab, setTab] = useState<Tab>("viewer");
    const [openError, setOpenError] = useState<string | null>(null);
    const viewerRef = useRef<Viewer>(null);

    // The viewer sizes its canvas from its container, which has no size while
    // hidden. Nudge it to measure again when it becomes visible.
    useEffect(() => {
        if (tab === "viewer") window.dispatchEvent(new Event("resize"));
    }, [tab]);

    async function openInViewer(file: OutputFile) {
        setOpenError(null);
        try {
            // The same path a dropped file takes: sniff JSON vs binary, then
            // hand the parsed file to the viewer's controller.
            const blob = new Blob([file.bytes as BlobPart]);
            const simulariumFile = await loadSimulariumFile(blob);
            setTab("viewer");
            await viewerRef.current?.loadFile(simulariumFile, file.name);
        } catch (reason) {
            setOpenError(reason instanceof Error ? reason.message : String(reason));
        }
    }

    return (
        <div className="app-shell">
            <nav className="tab-bar" role="tablist" aria-label="Sections">
                <span className="app-name">Simularium RS</span>
                {TABS.map(({ id, label }) => (
                    <button
                        key={id}
                        role="tab"
                        id={`tab-${id}`}
                        aria-selected={tab === id}
                        aria-controls={`panel-${id}`}
                        className={tab === id ? "tab active" : "tab"}
                        onClick={() => setTab(id)}
                    >
                        {label}
                    </button>
                ))}
            </nav>
            <div
                role="tabpanel"
                id="panel-viewer"
                aria-labelledby="tab-viewer"
                className="tab-panel"
                hidden={tab !== "viewer"}
            >
                <Viewer ref={viewerRef} localBackendServer={SIMULARIUM_USE_LOCAL_BACKEND} />
            </div>
            <div
                role="tabpanel"
                id="panel-convert"
                aria-labelledby="tab-convert"
                className="tab-panel"
                hidden={tab !== "convert"}
            >
                <ConvertPanel onOpenInViewer={openInViewer} openError={openError} />
            </div>
        </div>
    );
}
