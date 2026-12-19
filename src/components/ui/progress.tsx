import { cn } from "@/lib/utils";

interface ProgressProps {
  value: number;
  className?: string;
  indicatorClassName?: string;
  indeterminate?: boolean;
  striped?: boolean;
}

/** Value is 0..1. */
function Progress({ value, className, indicatorClassName, indeterminate, striped }: ProgressProps) {
  const pct = Math.max(0, Math.min(1, value)) * 100;
  return (
    <div
      role="progressbar"
      aria-valuenow={Math.round(pct)}
      className={cn("relative h-2 w-full overflow-hidden rounded-full bg-muted", className)}
    >
      <div
        className={cn(
          "h-full rounded-full brand-gradient transition-[width] duration-300 ease-out",
          (striped || indeterminate) && "progress-stripes",
          indicatorClassName,
        )}
        style={{ width: indeterminate ? "100%" : `${pct}%`, opacity: indeterminate ? 0.5 : 1 }}
      />
    </div>
  );
}

export { Progress };
