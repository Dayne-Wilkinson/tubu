import * as React from "react";
import { toast } from "sonner";
import {
  ExternalLink,
  FolderOpen,
  History as HistoryIcon,
  MoreHorizontal,
  RotateCcw,
  Search,
  Globe,
  Trash2,
} from "lucide-react";
import { DropdownMenu } from "radix-ui";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Tooltip } from "@/components/ui/tooltip";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { EmptyState, PageHeader, Thumb } from "@/components/common";
import { api, errorMessage } from "@/lib/ipc";
import { formatBytes, formatDate } from "@/lib/format";
import type { HistoryEntry } from "@/lib/types";
import { useApp } from "@/store/app";

const PAGE = 100;

function MenuItem({
  icon: Icon,
  children,
  onSelect,
  destructive,
}: {
  icon: React.ComponentType<{ className?: string }>;
  children: React.ReactNode;
  onSelect: () => void;
  destructive?: boolean;
}) {
  return (
    <DropdownMenu.Item
      onSelect={onSelect}
      className={`flex cursor-pointer items-center gap-2 rounded-sm px-2 py-1.5 text-sm outline-none select-none focus:bg-accent ${destructive ? "text-destructive" : ""}`}
    >
      <Icon className="size-4" />
      {children}
    </DropdownMenu.Item>
  );
}

export function HistoryScreen() {
  const openUrlInAdd = useApp((s) => s.openUrlInAdd);
  const completedCount = useApp((s) => s.jobs.filter((j) => j.status === "completed").length);
  const view = useApp((s) => s.view);
  const [query, setQuery] = React.useState("");
  const [entries, setEntries] = React.useState<HistoryEntry[]>([]);
  const [hasMore, setHasMore] = React.useState(false);
  const [loading, setLoading] = React.useState(true);
  const [confirmClear, setConfirmClear] = React.useState(false);

  const load = React.useCallback(async (q: string, offset = 0) => {
    setLoading(true);
    try {
      const page = await api.listHistory(q, PAGE, offset);
      setEntries((prev) => (offset === 0 ? page : [...prev, ...page]));
      setHasMore(page.length === PAGE);
    } catch (e) {
      toast.error("Couldn't load history", { description: errorMessage(e) });
    } finally {
      setLoading(false);
    }
  }, []);

  React.useEffect(() => {
    if (view !== "history") return;
    const t = setTimeout(() => void load(query), query ? 200 : 0);
    return () => clearTimeout(t);
  }, [query, load, completedCount, view]);

  const openFile = async (e: HistoryEntry, reveal: boolean) => {
    if (!e.path || !(await api.pathExists(e.path))) {
      toast.error("The file isn't there any more", { description: e.path ?? undefined });
      return;
    }
    try {
      await (reveal ? api.revealPath(e.path) : api.openPath(e.path));
    } catch (err) {
      toast.error("Couldn't open it", { description: errorMessage(err) });
    }
  };

  const remove = async (e: HistoryEntry) => {
    try {
      await api.deleteHistory(e.id);
      setEntries((prev) => prev.filter((x) => x.id !== e.id));
    } catch (err) {
      toast.error("Couldn't remove entry", { description: errorMessage(err) });
    }
  };

  return (
    <div>
      <PageHeader
        title="History"
        description="Everything Tubu has downloaded. Videos here are skipped in future playlist downloads unless you choose them again."
        actions={
          entries.length > 0 && (
            <Button variant="ghost" size="sm" onClick={() => setConfirmClear(true)}>
              <Trash2 />
              Clear history
            </Button>
          )
        }
      />

      <div className="relative mb-4">
        <Search className="absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
        <Input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Search by title, channel or playlist"
          className="h-10 pl-9"
        />
      </div>

      {!loading && entries.length === 0 ? (
        <EmptyState
          icon={HistoryIcon}
          title={query ? "No matches" : "No downloads yet"}
          description={query ? "Try a different search." : "Completed downloads show up here."}
        />
      ) : (
        <div className="divide-y divide-border/60 overflow-hidden rounded-xl border bg-card/70 backdrop-blur">
          {entries.map((e) => (
            <div key={e.id} className="group flex items-center gap-4 px-4 py-3">
              <Thumb src={e.thumbnail} className="aspect-video w-28" rounded="rounded-md" />
              <div className="min-w-0 flex-1">
                <div className="truncate font-medium" title={e.title}>
                  {e.title}
                </div>
                <div className="mt-0.5 truncate text-xs text-muted-foreground">
                  {[e.channel, e.playlist && `Playlist: ${e.playlist}`].filter(Boolean).join(" · ")}
                </div>
                <div className="mt-1 flex gap-3 font-mono text-[11px] text-muted-foreground">
                  <span>{formatDate(e.completedAt)}</span>
                  {e.size ? <span>{formatBytes(e.size)}</span> : null}
                  {e.summary && <span className="truncate">{e.summary}</span>}
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-0.5">
                {e.path && (
                  <>
                    <Tooltip content="Open file">
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        onClick={() => void openFile(e, false)}
                      >
                        <ExternalLink />
                      </Button>
                    </Tooltip>
                    <Tooltip content="Show in folder">
                      <Button variant="ghost" size="icon-sm" onClick={() => void openFile(e, true)}>
                        <FolderOpen />
                      </Button>
                    </Tooltip>
                  </>
                )}
                <DropdownMenu.Root>
                  <DropdownMenu.Trigger asChild>
                    <Button variant="ghost" size="icon-sm">
                      <MoreHorizontal />
                    </Button>
                  </DropdownMenu.Trigger>
                  <DropdownMenu.Portal>
                    <DropdownMenu.Content
                      align="end"
                      sideOffset={4}
                      className="z-50 min-w-44 rounded-md border bg-popover p-1 text-popover-foreground shadow-lg"
                    >
                      <MenuItem icon={RotateCcw} onSelect={() => openUrlInAdd(e.url)}>
                        Download again
                      </MenuItem>
                      <MenuItem icon={Globe} onSelect={() => void api.openUrl(e.url)}>
                        Open on YouTube
                      </MenuItem>
                      <DropdownMenu.Separator className="my-1 h-px bg-border" />
                      <MenuItem icon={Trash2} destructive onSelect={() => void remove(e)}>
                        Remove from history
                      </MenuItem>
                    </DropdownMenu.Content>
                  </DropdownMenu.Portal>
                </DropdownMenu.Root>
              </div>
            </div>
          ))}
          {hasMore && (
            <div className="p-3 text-center">
              <Button
                variant="ghost"
                size="sm"
                disabled={loading}
                onClick={() => void load(query, entries.length)}
              >
                Load more
              </Button>
            </div>
          )}
        </div>
      )}

      <Dialog open={confirmClear} onOpenChange={setConfirmClear}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Clear download history?</DialogTitle>
            <DialogDescription>
              This removes the list only; your files stay where they are. Previously downloaded
              videos will no longer be skipped automatically.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirmClear(false)}>
              Cancel
            </Button>
            <Button
              variant="destructive"
              onClick={async () => {
                try {
                  await api.clearHistory();
                  setEntries([]);
                  setConfirmClear(false);
                } catch (e) {
                  toast.error("Couldn't clear history", { description: errorMessage(e) });
                }
              }}
            >
              Clear history
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
