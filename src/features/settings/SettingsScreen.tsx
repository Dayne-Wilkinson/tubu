import * as React from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import {
  CheckCircle2,
  CircleAlert,
  Download,
  ExternalLink,
  FileCog,
  FolderOpen,
  Loader2,
  Minus,
  Monitor,
  Moon,
  Plus,
  RefreshCw,
  RotateCcw,
  Sun,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Progress } from "@/components/ui/progress";
import { Tooltip } from "@/components/ui/tooltip";
import { FieldRow, FolderField, PageHeader, Section } from "@/components/common";
import { api, errorMessage } from "@/lib/ipc";
import { formatBytes, formatDate } from "@/lib/format";
import type { Settings, ToolStatus, UpdateInfo } from "@/lib/types";
import { useApp } from "@/store/app";
import { cn } from "@/lib/utils";
import { UpdateSettingsRows } from "@/features/update/UpdateUi";

const DEFAULT_TEMPLATE = "%(title)s [%(id)s].%(ext)s";

function Stepper({
  value,
  min,
  max,
  onChange,
}: {
  value: number;
  min: number;
  max: number;
  onChange: (v: number) => void;
}) {
  return (
    <div className="flex items-center rounded-md border bg-background/60">
      <Button
        variant="ghost"
        size="icon-sm"
        disabled={value <= min}
        onClick={() => onChange(Math.max(min, value - 1))}
      >
        <Minus />
      </Button>
      <span className="w-8 text-center font-mono text-sm">{value}</span>
      <Button
        variant="ghost"
        size="icon-sm"
        disabled={value >= max}
        onClick={() => onChange(Math.min(max, value + 1))}
      >
        <Plus />
      </Button>
    </div>
  );
}

/** Text input that commits on blur / Enter. */
function CommitInput({
  value,
  onCommit,
  className,
  placeholder,
}: {
  value: string;
  onCommit: (v: string) => void;
  className?: string;
  placeholder?: string;
}) {
  const [text, setText] = React.useState(value);
  React.useEffect(() => setText(value), [value]);
  return (
    <Input
      value={text}
      placeholder={placeholder}
      spellCheck={false}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => text !== value && onCommit(text)}
      onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
      className={className}
    />
  );
}

function ToolCard({ tool, settings }: { tool: ToolStatus; settings: Settings }) {
  const progress = useApp((s) => s.toolProgress[tool.id]);
  const refreshTools = useApp((s) => s.refreshTools);
  const updateSettings = useApp((s) => s.updateSettings);
  const [busy, setBusy] = React.useState(false);
  const [update, setUpdate] = React.useState<UpdateInfo | null>(null);
  const [checking, setChecking] = React.useState(false);
  const working = busy && progress && progress.phase !== "done" && progress.phase !== "error";

  const install = async () => {
    setBusy(true);
    try {
      if (tool.id === "yt-dlp" && tool.installed) await api.updateYtdlp();
      else await api.installTool(tool.id);
      await refreshTools();
      setUpdate(null);
      toast.success(`${tool.name} is ready`);
    } catch (e) {
      toast.error(`Couldn't install ${tool.name}`, { description: errorMessage(e) });
    } finally {
      setBusy(false);
    }
  };

  const check = async () => {
    setChecking(true);
    try {
      const info = await api.checkYtdlpUpdate();
      setUpdate(info);
      if (!info.updateAvailable) toast.success(`yt-dlp ${info.current ?? ""} is up to date`);
    } catch (e) {
      toast.error("Couldn't check for updates", { description: errorMessage(e) });
    } finally {
      setChecking(false);
    }
  };

  const setOverride = async (path: string | null) => {
    const overrides = { ...settings.toolOverrides };
    if (path) overrides[tool.id] = path;
    else delete overrides[tool.id];
    await updateSettings({ toolOverrides: overrides });
    await refreshTools();
  };

  const browse = async () => {
    const picked = await open({ multiple: false, directory: false, title: `Choose ${tool.name}` });
    if (typeof picked === "string") await setOverride(picked);
  };

  return (
    <div className="py-3.5">
      <div className="flex items-center gap-3">
        {tool.installed ? (
          <CheckCircle2 className="size-5 shrink-0 text-success" />
        ) : (
          <CircleAlert
            className={cn(
              "size-5 shrink-0",
              tool.required ? "text-destructive" : "text-muted-foreground",
            )}
          />
        )}
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium">{tool.name}</span>
            {tool.version && (
              <span className="font-mono text-xs text-muted-foreground">{tool.version}</span>
            )}
            {tool.overridden && <Badge variant="outline">Custom path</Badge>}
            {tool.installed && !tool.managed && !tool.overridden && (
              <Badge variant="outline">System</Badge>
            )}
            {!tool.required && <Badge variant="secondary">Optional</Badge>}
          </div>
          <div className="truncate text-xs text-muted-foreground" title={tool.path ?? undefined}>
            {tool.path ??
              (tool.autoInstall ? "Not installed" : "Install it with your package manager")}
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {tool.id === "yt-dlp" && tool.installed && tool.managed && (
            <Button
              variant="ghost"
              size="sm"
              disabled={checking || busy}
              onClick={() => void check()}
            >
              {checking ? <Loader2 className="animate-spin" /> : <RefreshCw />}
              Check for updates
            </Button>
          )}
          {tool.autoInstall &&
            (!tool.installed || (update?.updateAvailable && tool.id === "yt-dlp")) && (
              <Button variant="outline" size="sm" disabled={busy} onClick={() => void install()}>
                {busy ? <Loader2 className="animate-spin" /> : <Download />}
                {tool.installed ? `Update to ${update?.latest}` : "Install"}
              </Button>
            )}
          {tool.autoInstall && tool.installed && tool.managed && tool.id !== "yt-dlp" && (
            <Tooltip content="Download again">
              <Button variant="ghost" size="icon-sm" disabled={busy} onClick={() => void install()}>
                {busy ? <Loader2 className="animate-spin" /> : <RotateCcw />}
              </Button>
            </Tooltip>
          )}
          <Tooltip content="Use a different executable">
            <Button variant="ghost" size="icon-sm" onClick={() => void browse()}>
              <FileCog />
            </Button>
          </Tooltip>
          {tool.overridden && (
            <Tooltip content="Stop using the custom path">
              <Button variant="ghost" size="icon-sm" onClick={() => void setOverride(null)}>
                <X />
              </Button>
            </Tooltip>
          )}
        </div>
      </div>
      {working && progress && (
        <div className="mt-2 flex items-center gap-3 pl-8">
          <Progress
            value={progress.total ? progress.downloaded / progress.total : 0}
            indeterminate={!progress.total || progress.phase !== "downloading"}
            className="h-1.5"
          />
          <span className="shrink-0 font-mono text-[11px] text-muted-foreground">
            {progress.phase === "downloading" ? formatBytes(progress.downloaded) : progress.phase}
          </span>
        </div>
      )}
    </div>
  );
}

const THEMES = [
  { id: "dark", label: "Dark", icon: Moon },
  { id: "light", label: "Light", icon: Sun },
  { id: "system", label: "System", icon: Monitor },
] as const;

export function SettingsScreen() {
  const settings = useApp((s) => s.settings);
  const info = useApp((s) => s.info);
  const tools = useApp((s) => s.tools);
  const updateSettings = useApp((s) => s.updateSettings);

  if (!settings || !info) return null;
  const aria2 = tools.find((t) => t.id === "aria2");
  const set = (patch: Partial<Settings>) => void updateSettings(patch);
  const openFolder = (path: string) =>
    api
      .openPath(path)
      .catch((e) => toast.error("Couldn't open folder", { description: errorMessage(e) }));

  return (
    <div className="space-y-4">
      <PageHeader title="Settings" description="Changes are saved automatically." />

      <Section title="Downloads">
        <div className="py-3">
          <div className="mb-2 text-sm font-medium">Default folder</div>
          <FolderField
            value={settings.downloadDir ?? ""}
            onChange={(downloadDir) => set({ downloadDir })}
            placeholder={info.defaultDownloadDir}
          />
        </div>
        <FieldRow label="Simultaneous downloads" hint="How many videos download at the same time">
          <Stepper
            value={settings.maxConcurrent}
            min={1}
            max={10}
            onChange={(maxConcurrent) => set({ maxConcurrent })}
          />
        </FieldRow>
        <FieldRow
          label="Parallel fragments"
          hint="Segments fetched at once for streamed formats (yt-dlp -N)"
        >
          <Stepper
            value={settings.fragments}
            min={1}
            max={32}
            onChange={(fragments) => set({ fragments })}
          />
        </FieldRow>
        <FieldRow
          label="Speed limit"
          hint="Per download, e.g. 5M or 800K. Leave empty for unlimited."
        >
          <CommitInput
            value={settings.rateLimit ?? ""}
            onCommit={(v) => set({ rateLimit: v.trim() || null })}
            placeholder="Unlimited"
            className="w-36 font-mono"
          />
        </FieldRow>
        <FieldRow
          label="Automatic retries"
          hint="Failed downloads go to the back of the queue and retry in a slower, safer mode"
        >
          <Stepper
            value={settings.autoRetries}
            min={0}
            max={5}
            onChange={(autoRetries) => set({ autoRetries })}
          />
        </FieldRow>
      </Section>

      <Section
        title="Acceleration"
        description="aria2c opens several connections per file, which is often much faster for direct downloads."
      >
        <FieldRow
          label="Use aria2c"
          hint={
            aria2?.installed
              ? `Version ${aria2.version ?? "unknown"}`
              : aria2?.autoInstall
                ? "Not installed; install it under Tools below"
                : "Install aria2 with your package manager to enable this"
          }
        >
          <Switch
            checked={settings.useAria2 && !!aria2?.installed}
            disabled={!aria2?.installed}
            onCheckedChange={(useAria2) => set({ useAria2 })}
          />
        </FieldRow>
        <FieldRow label="Connections per file">
          <Stepper
            value={settings.aria2Connections}
            min={1}
            max={16}
            onChange={(aria2Connections) => set({ aria2Connections })}
          />
        </FieldRow>
      </Section>

      <Section title="Files">
        <div className="py-3">
          <div className="mb-1 flex items-center justify-between">
            <div className="text-sm font-medium">File name</div>
            <div className="flex gap-1">
              {settings.filenameTemplate !== DEFAULT_TEMPLATE && (
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => set({ filenameTemplate: DEFAULT_TEMPLATE })}
                >
                  <RotateCcw />
                  Reset
                </Button>
              )}
              <Button
                variant="ghost"
                size="sm"
                onClick={() => void api.openUrl("https://github.com/yt-dlp/yt-dlp#output-template")}
              >
                <ExternalLink />
                Template help
              </Button>
            </div>
          </div>
          <CommitInput
            value={settings.filenameTemplate}
            onCommit={(filenameTemplate) => set({ filenameTemplate })}
            className="font-mono text-xs"
          />
          <p className="mt-1.5 text-xs text-muted-foreground">
            yt-dlp output template, e.g.{" "}
            <code className="font-mono">%(upload_date)s - %(title)s.%(ext)s</code>
          </p>
        </div>
        <FieldRow label="Playlist subfolder" hint="Save each playlist into a folder named after it">
          <Switch
            checked={settings.playlistSubfolder}
            onCheckedChange={(playlistSubfolder) => set({ playlistSubfolder })}
          />
        </FieldRow>
        <FieldRow
          label="Number playlist files"
          hint="Prefix files with their position, like “03 - Title”"
        >
          <Switch
            checked={settings.playlistNumbering}
            onCheckedChange={(playlistNumbering) => set({ playlistNumbering })}
          />
        </FieldRow>
        <FieldRow
          label="Skip videos already downloaded"
          hint="Remembers finished downloads so playlists only fetch new videos"
        >
          <Switch
            checked={settings.useArchive}
            onCheckedChange={(useArchive) => set({ useArchive })}
          />
        </FieldRow>
        <FieldRow
          label="Show auto-translated captions"
          hint="List YouTube's machine translations in the subtitle picker"
        >
          <Switch
            checked={settings.showAutoTranslated}
            onCheckedChange={(showAutoTranslated) => set({ showAutoTranslated })}
          />
        </FieldRow>
      </Section>

      <Section
        title="Tools"
        description={
          <>
            Stored in <span className="font-mono selectable">{info.toolsDir}</span>
          </>
        }
      >
        {tools.map((t) => (
          <ToolCard key={t.id} tool={t} settings={settings} />
        ))}
        <FieldRow
          label="Keep yt-dlp up to date"
          hint={
            settings.lastUpdateCheck
              ? `Checks daily. Last checked ${formatDate(settings.lastUpdateCheck)}`
              : "Checks daily for a new release"
          }
        >
          <Switch
            checked={settings.autoUpdateYtdlp}
            onCheckedChange={(autoUpdateYtdlp) => set({ autoUpdateYtdlp })}
          />
        </FieldRow>
      </Section>

      <Section title="Appearance">
        <FieldRow label="Theme">
          <div className="flex gap-1 rounded-lg border bg-background/60 p-1">
            {THEMES.map(({ id, label, icon: Icon }) => (
              <button
                key={id}
                onClick={() => set({ theme: id })}
                className={cn(
                  "flex cursor-pointer items-center gap-1.5 rounded-md px-3 py-1 text-sm transition-colors",
                  settings.theme === id
                    ? "bg-card text-foreground shadow-sm"
                    : "text-muted-foreground hover:text-foreground",
                )}
              >
                <Icon className="size-3.5" />
                {label}
              </button>
            ))}
          </div>
        </FieldRow>
      </Section>

      <Section title="About">
        <FieldRow label="Tubu" hint={`Version ${info.version} · ${info.os} ${info.arch}`}>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => void api.openUrl("https://github.com/Dayne-Wilkinson/tubu")}
          >
            <ExternalLink />
            GitHub
          </Button>
        </FieldRow>
        <UpdateSettingsRows />
        <FieldRow
          label={info.portable ? "Portable mode" : "Installed mode"}
          hint={
            info.portable
              ? "Settings, history and tools live next to Tubu, so the whole folder can be moved."
              : "Settings, history and tools are stored in your user profile."
          }
        >
          <Button variant="ghost" size="sm" onClick={() => void openFolder(info.dataDir)}>
            <FolderOpen />
            Data folder
          </Button>
        </FieldRow>
        <FieldRow label="Logs" hint="Useful when reporting a problem">
          <Button variant="ghost" size="sm" onClick={() => void openFolder(info.logDir)}>
            <FolderOpen />
            Open logs
          </Button>
        </FieldRow>
      </Section>
    </div>
  );
}
