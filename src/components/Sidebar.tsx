import { Download, History, Layers, PlusCircle, Settings as SettingsIcon } from "lucide-react";
import { motion } from "motion/react";
import { useApp, type View } from "@/store/app";
import { isActive } from "@/lib/options";
import { formatSpeed } from "@/lib/format";
import { cn } from "@/lib/utils";
import { UpdateSidebarCard } from "@/features/update/UpdateUi";

const NAV: { view: View; label: string; icon: React.ComponentType<{ className?: string }> }[] = [
  { view: "add", label: "New download", icon: PlusCircle },
  { view: "downloads", label: "Downloads", icon: Download },
  { view: "history", label: "History", icon: History },
  { view: "presets", label: "Presets", icon: Layers },
  { view: "settings", label: "Settings", icon: SettingsIcon },
];

export function Logo({ className }: { className?: string }) {
  return <img src="/tubu.svg" alt="" draggable={false} className={cn("size-8", className)} />;
}

export function Sidebar() {
  const view = useApp((s) => s.view);
  const setView = useApp((s) => s.setView);
  const jobs = useApp((s) => s.jobs);
  const info = useApp((s) => s.info);

  const active = jobs.filter(isActive);
  const queued = jobs.filter((j) => j.status === "queued").length;
  const failed = jobs.filter((j) => j.status === "failed").length;
  const speed = active.reduce((sum, j) => sum + (j.speed ?? 0), 0);

  return (
    <aside className="flex w-60 shrink-0 flex-col border-r bg-sidebar/80 backdrop-blur">
      <div className="flex items-center gap-2.5 px-5 pt-5 pb-6">
        <Logo />
        <div>
          <div className="text-lg leading-none font-bold tracking-tight">Tubu</div>
          <div className="mt-1 text-[11px] text-muted-foreground">YouTube downloader</div>
        </div>
      </div>

      <nav className="flex flex-col gap-1 px-3">
        {NAV.map(({ view: v, label, icon: Icon }) => {
          const selected = v === view;
          const badge =
            v === "downloads" && active.length + queued > 0
              ? active.length + queued
              : v === "downloads" && failed > 0
                ? failed
                : null;
          return (
            <button
              key={v}
              onClick={() => setView(v)}
              className={cn(
                "relative flex h-10 cursor-pointer items-center gap-3 rounded-lg px-3 text-sm font-medium transition-colors",
                selected
                  ? "text-foreground"
                  : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
              )}
            >
              {selected && (
                <motion.span
                  layoutId="nav-active"
                  className="absolute inset-0 rounded-lg border bg-card shadow-sm"
                  transition={{ type: "spring", stiffness: 500, damping: 40 }}
                />
              )}
              <Icon className={cn("relative size-4", selected && "text-primary")} />
              <span className="relative">{label}</span>
              {badge != null && (
                <span
                  className={cn(
                    "relative ml-auto min-w-5 rounded-full px-1.5 py-px text-center text-[11px] font-semibold",
                    active.length + queued > 0
                      ? "brand-gradient text-white"
                      : "bg-destructive/20 text-destructive",
                  )}
                >
                  {badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="mt-auto space-y-3 p-4">
        <UpdateSidebarCard />
        {active.length > 0 && (
          <button
            onClick={() => setView("downloads")}
            className="w-full cursor-pointer rounded-lg border bg-card/60 p-3 text-left transition-colors hover:bg-card"
          >
            <div className="flex items-center justify-between text-xs">
              <span className="font-medium">
                {active.length} active
                {queued > 0 ? `, ${queued} queued` : ""}
              </span>
              <span className="font-mono text-muted-foreground">{formatSpeed(speed)}</span>
            </div>
            <div className="mt-2 h-1 overflow-hidden rounded-full bg-muted">
              <div
                className="h-full brand-gradient transition-[width] duration-500"
                style={{
                  width: `${(active.reduce((s, j) => s + j.progress, 0) / active.length) * 100}%`,
                }}
              />
            </div>
          </button>
        )}
        <div className="flex items-center justify-between px-1 text-[11px] text-muted-foreground">
          <span>v{info?.version ?? "—"}</span>
          {info?.portable && (
            <span className="rounded border px-1.5 py-px font-medium tracking-wide uppercase">
              Portable
            </span>
          )}
        </div>
      </div>
    </aside>
  );
}
