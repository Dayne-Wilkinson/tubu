import * as React from "react";
import { Copy } from "lucide-react";
import { toast } from "sonner";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { api } from "@/lib/ipc";
import type { Job } from "@/lib/types";

export function LogDialog({ job, onClose }: { job: Job | null; onClose: () => void }) {
  const [lines, setLines] = React.useState<string[]>([]);
  const bottom = React.useRef<HTMLDivElement>(null);
  const id = job?.id;

  React.useEffect(() => {
    if (id == null) return;
    let alive = true;
    const load = () =>
      api.jobLog(id).then((l) => {
        if (alive) setLines(l);
      });
    void load();
    const t = setInterval(load, 1000);
    return () => {
      alive = false;
      clearInterval(t);
    };
  }, [id]);

  React.useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [lines.length]);

  return (
    <Dialog open={job != null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-4xl">
        <DialogHeader>
          <DialogTitle className="line-clamp-1 pr-6">Log: {job?.title}</DialogTitle>
          <DialogDescription className="flex items-center justify-between">
            <span>yt-dlp output for this download.</span>
            <Button
              variant="outline"
              size="sm"
              onClick={async () => {
                await writeText(lines.join("\n"));
                toast.success("Log copied");
              }}
            >
              <Copy />
              Copy
            </Button>
          </DialogDescription>
        </DialogHeader>
        <div className="h-[55vh] overflow-auto rounded-lg border bg-black/40 p-3 font-mono text-[11px] leading-relaxed text-foreground/90 scrollbar-thin selectable">
          {lines.length === 0 ? (
            <span className="text-muted-foreground">No output yet.</span>
          ) : (
            lines.map((l, i) => (
              <div
                key={i}
                className={
                  l.startsWith("ERROR")
                    ? "text-destructive"
                    : l.startsWith("WARNING")
                      ? "text-warning"
                      : l.startsWith("$")
                        ? "text-primary"
                        : undefined
                }
              >
                {l}
              </div>
            ))
          )}
          <div ref={bottom} />
        </div>
      </DialogContent>
    </Dialog>
  );
}
