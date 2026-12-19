import { CheckCircle2, CircleAlert, Download, Loader2, Package } from "lucide-react";
import { motion } from "motion/react";
import { Button } from "@/components/ui/button";
import { Progress } from "@/components/ui/progress";
import { Badge } from "@/components/ui/badge";
import { Logo } from "@/components/Sidebar";
import { useApp } from "@/store/app";
import { formatBytes } from "@/lib/format";
import type { ToolProgress, ToolStatus } from "@/lib/types";

const PHASE_LABELS: Record<ToolProgress["phase"], string> = {
  downloading: "Downloading",
  verifying: "Verifying checksum",
  extracting: "Extracting",
  done: "Installed",
  error: "Failed",
};

function ToolRow({ tool, progress }: { tool: ToolStatus; progress?: ToolProgress }) {
  const working = progress && progress.phase !== "done" && progress.phase !== "error";
  const fraction =
    progress?.phase === "downloading" && progress.total
      ? progress.downloaded / progress.total
      : undefined;

  return (
    <div className="flex items-center gap-4 rounded-lg border bg-background/40 p-4">
      <div className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-muted">
        {tool.installed || progress?.phase === "done" ? (
          <CheckCircle2 className="size-5 text-success" />
        ) : progress?.phase === "error" ? (
          <CircleAlert className="size-5 text-destructive" />
        ) : working ? (
          <Loader2 className="size-5 animate-spin text-primary" />
        ) : (
          <Package className="size-5 text-muted-foreground" />
        )}
      </div>
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="font-medium">{tool.name}</span>
          {tool.required ? (
            <Badge variant="secondary">Required</Badge>
          ) : (
            <Badge variant="outline">Optional</Badge>
          )}
          {tool.version && (
            <span className="font-mono text-xs text-muted-foreground">{tool.version}</span>
          )}
        </div>
        <div className="mt-0.5 truncate text-xs text-muted-foreground">
          {progress?.phase === "error"
            ? progress.message
            : !tool.autoInstall && !tool.installed
              ? "Install it with your system package manager to enable it"
              : tool.description}
        </div>
        {working && (
          <div className="mt-2 flex items-center gap-3">
            <Progress
              value={fraction ?? 0}
              indeterminate={fraction === undefined}
              className="h-1.5"
            />
            <span className="shrink-0 font-mono text-[11px] text-muted-foreground">
              {PHASE_LABELS[progress.phase]}
              {progress.phase === "downloading" &&
                ` ${formatBytes(progress.downloaded)}${progress.total ? ` / ${formatBytes(progress.total)}` : ""}`}
            </span>
          </div>
        )}
      </div>
    </div>
  );
}

export function SetupScreen() {
  const tools = useApp((s) => s.tools);
  const progress = useApp((s) => s.toolProgress);
  const installing = useApp((s) => s.installing);
  const installMissing = useApp((s) => s.installMissing);
  const info = useApp((s) => s.info);

  return (
    <div className="flex h-full items-center justify-center overflow-y-auto p-8 app-backdrop scrollbar-thin">
      <motion.div
        initial={{ opacity: 0, y: 12 }}
        animate={{ opacity: 1, y: 0 }}
        className="w-full max-w-xl"
      >
        <div className="mb-8 flex flex-col items-center text-center">
          <Logo className="size-16" />
          <h1 className="mt-4 text-3xl font-bold tracking-tight">
            Welcome to <span className="brand-text">Tubu</span>
          </h1>
          <p className="mt-2 max-w-md text-sm text-muted-foreground">
            Tubu uses a few open-source tools to fetch and assemble your videos. They're downloaded
            once from their official releases, verified, and kept up to date automatically.
          </p>
        </div>

        <div className="space-y-2.5 rounded-xl border bg-card/70 p-4 backdrop-blur">
          {tools.map((t) => (
            <ToolRow key={t.id} tool={t} progress={progress[t.id]} />
          ))}
        </div>

        <div className="mt-6 flex flex-col items-center gap-3">
          <Button variant="brand" size="lg" disabled={installing} onClick={() => installMissing()}>
            {installing ? <Loader2 className="animate-spin" /> : <Download />}
            {installing ? "Installing…" : "Download tools"}
          </Button>
          {info && (
            <p className="max-w-md text-center text-xs text-muted-foreground">
              Tools are stored in <span className="font-mono selectable">{info.toolsDir}</span>
              {info.portable ? " next to Tubu (portable mode)." : "."}
            </p>
          )}
        </div>
      </motion.div>
    </div>
  );
}
