import * as React from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Toaster } from "sonner";
import { AlertTriangle, Loader2 } from "lucide-react";
import { TooltipProvider } from "@/components/ui/tooltip";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Sidebar } from "@/components/Sidebar";
import { SetupScreen } from "@/features/setup/SetupScreen";
import { AddScreen } from "@/features/add/AddScreen";
import { DownloadsScreen } from "@/features/downloads/DownloadsScreen";
import { HistoryScreen } from "@/features/history/HistoryScreen";
import { PresetsScreen } from "@/features/presets/PresetsScreen";
import { SettingsScreen } from "@/features/settings/SettingsScreen";
import { UpdateRestartDialog } from "@/features/update/UpdateUi";
import { missingRequiredTools, useApp, type View } from "@/store/app";
import { useAppUpdates } from "@/store/update";
import { classifyUrl } from "@/lib/format";
import { isActive } from "@/lib/options";
import { cn } from "@/lib/utils";

function useTheme(theme: string | undefined) {
  React.useEffect(() => {
    const root = document.documentElement;
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const dark = theme === "system" ? media.matches : theme !== "light";
      root.classList.toggle("dark", dark);
      root.style.colorScheme = dark ? "dark" : "light";
    };
    apply();
    if (theme === "system") {
      media.addEventListener("change", apply);
      return () => media.removeEventListener("change", apply);
    }
  }, [theme]);
}

/** Pasting a YouTube link anywhere outside a text field starts a new download. */
function useGlobalPaste() {
  const openUrlInAdd = useApp((s) => s.openUrlInAdd);
  React.useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest("input, textarea, [contenteditable=true]")) return;
      const text = e.clipboardData?.getData("text") ?? "";
      const kind = classifyUrl(text);
      if (kind.kind !== "invalid") {
        e.preventDefault();
        openUrlInAdd(kind.url);
      }
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, [openUrlInAdd]);
}

function useCloseGuard() {
  const [asking, setAsking] = React.useState(false);
  React.useEffect(() => {
    const win = getCurrentWindow();
    const unlisten = win.onCloseRequested((event) => {
      const busy = useApp.getState().jobs.some((j) => isActive(j) || j.status === "queued");
      if (busy) {
        event.preventDefault();
        setAsking(true);
      }
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, []);
  return { asking, setAsking };
}

const SCREENS: Record<View, React.ComponentType> = {
  add: AddScreen,
  downloads: DownloadsScreen,
  history: HistoryScreen,
  presets: PresetsScreen,
  settings: SettingsScreen,
};

function Shell() {
  const view = useApp((s) => s.view);
  const { asking, setAsking } = useCloseGuard();
  useGlobalPaste();
  useAppUpdates();
  const activeCount = useApp(
    (s) => s.jobs.filter((j) => isActive(j) || j.status === "queued").length,
  );

  return (
    <div className="flex h-full">
      <Sidebar />
      <main className="relative min-w-0 flex-1 app-backdrop">
        {(Object.keys(SCREENS) as View[]).map((v) => {
          const Screen = SCREENS[v];
          return (
            <div
              key={v}
              className={cn(
                "absolute inset-0 overflow-y-auto scrollbar-thin",
                v !== view && "hidden",
              )}
            >
              <div className="mx-auto max-w-5xl px-8 py-7">
                <Screen />
              </div>
            </div>
          );
        })}
      </main>

      <Dialog open={asking} onOpenChange={setAsking}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Downloads are still running</DialogTitle>
            <DialogDescription>
              {activeCount} download{activeCount === 1 ? " is" : "s are"} active or queued. Closing
              Tubu stops them; partially downloaded files are discarded.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setAsking(false)}>
              Keep downloading
            </Button>
            <Button variant="destructive" onClick={() => void getCurrentWindow().destroy()}>
              Quit anyway
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <UpdateRestartDialog />
    </div>
  );
}

export default function App() {
  const init = useApp((s) => s.init);
  const ready = useApp((s) => s.ready);
  const initError = useApp((s) => s.initError);
  const tools = useApp((s) => s.tools);
  const theme = useApp((s) => s.settings?.theme);
  useTheme(theme);

  React.useEffect(() => {
    void init();
  }, [init]);

  let content: React.ReactNode;
  if (!ready) {
    content = (
      <div className="flex h-full items-center justify-center app-backdrop">
        <Loader2 className="size-6 animate-spin text-muted-foreground" />
      </div>
    );
  } else if (initError) {
    content = (
      <div className="flex h-full items-center justify-center p-8">
        <div className="max-w-md rounded-xl border bg-card p-6 text-center">
          <AlertTriangle className="mx-auto size-8 text-destructive" />
          <h1 className="mt-3 text-lg font-semibold">Tubu couldn't start</h1>
          <p className="mt-2 text-sm break-words text-muted-foreground selectable">{initError}</p>
        </div>
      </div>
    );
  } else if (missingRequiredTools(tools).length > 0) {
    content = <SetupScreen />;
  } else {
    content = <Shell />;
  }

  return (
    <TooltipProvider>
      {content}
      <Toaster
        theme={theme === "light" ? "light" : theme === "system" ? "system" : "dark"}
        position="bottom-right"
        richColors
        closeButton
      />
    </TooltipProvider>
  );
}
