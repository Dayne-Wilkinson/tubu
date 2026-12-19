import * as React from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, ImageOff } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { formatDuration } from "@/lib/format";
import { cn } from "@/lib/utils";

export function Thumb({
  src,
  duration,
  className,
  rounded = "rounded-lg",
}: {
  src: string | null | undefined;
  duration?: number | null;
  className?: string;
  rounded?: string;
}) {
  const [failed, setFailed] = React.useState(false);
  return (
    <div className={cn("relative shrink-0 overflow-hidden bg-muted", rounded, className)}>
      {src && !failed ? (
        <img
          src={src}
          alt=""
          loading="lazy"
          draggable={false}
          referrerPolicy="no-referrer"
          className="size-full object-cover"
          onError={() => setFailed(true)}
        />
      ) : (
        <div className="flex size-full items-center justify-center text-muted-foreground/50">
          <ImageOff className="size-5" />
        </div>
      )}
      {duration ? (
        <span className="absolute right-1 bottom-1 rounded bg-black/75 px-1 py-px font-mono text-[10px] font-medium text-white">
          {formatDuration(duration)}
        </span>
      ) : null}
    </div>
  );
}

export function PageHeader({
  title,
  description,
  actions,
}: {
  title: string;
  description?: React.ReactNode;
  actions?: React.ReactNode;
}) {
  return (
    <div className="flex items-end justify-between gap-4 pb-5">
      <div className="min-w-0">
        <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
        {description ? <p className="mt-1 text-sm text-muted-foreground">{description}</p> : null}
      </div>
      {actions ? <div className="flex shrink-0 items-center gap-2">{actions}</div> : null}
    </div>
  );
}

export function EmptyState({
  icon: Icon,
  title,
  description,
  children,
}: {
  icon: React.ComponentType<{ className?: string }>;
  title: string;
  description?: React.ReactNode;
  children?: React.ReactNode;
}) {
  return (
    <div className="flex flex-col items-center justify-center gap-3 rounded-xl border border-dashed px-6 py-16 text-center">
      <div className="flex size-12 items-center justify-center rounded-full bg-muted">
        <Icon className="size-5 text-muted-foreground" />
      </div>
      <div>
        <div className="font-medium">{title}</div>
        {description ? (
          <div className="mt-1 max-w-sm text-sm text-muted-foreground">{description}</div>
        ) : null}
      </div>
      {children}
    </div>
  );
}

export async function pickFolder(defaultPath?: string | null): Promise<string | null> {
  const result = await open({
    directory: true,
    multiple: false,
    defaultPath: defaultPath ?? undefined,
  });
  return typeof result === "string" ? result : null;
}

export function FolderField({
  value,
  onChange,
  placeholder,
  className,
}: {
  value: string;
  onChange: (path: string) => void;
  placeholder?: string;
  className?: string;
}) {
  return (
    <div className={cn("flex gap-2", className)}>
      <Input
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        className="font-mono text-xs"
        spellCheck={false}
      />
      <Button
        variant="outline"
        onClick={async () => {
          const picked = await pickFolder(value);
          if (picked) onChange(picked);
        }}
      >
        <FolderOpen />
        Browse
      </Button>
    </div>
  );
}

/** A labelled row used in settings-style forms. */
export function FieldRow({
  label,
  hint,
  children,
  className,
}: {
  label: React.ReactNode;
  hint?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex items-center justify-between gap-6 py-3", className)}>
      <div className="min-w-0">
        <div className="text-sm font-medium">{label}</div>
        {hint ? <div className="mt-0.5 text-xs text-muted-foreground">{hint}</div> : null}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

export function Section({
  title,
  description,
  children,
  className,
}: {
  title: string;
  description?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("rounded-xl border bg-card/70 p-5", className)}>
      <div className="mb-2">
        <h2 className="font-semibold">{title}</h2>
        {description ? <p className="mt-0.5 text-xs text-muted-foreground">{description}</p> : null}
      </div>
      <div className="divide-y">{children}</div>
    </section>
  );
}
