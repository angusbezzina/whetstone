import { useEffect, useRef } from "react";
import { TooltipProvider } from "@/components/ui/tooltip";
import { Dashboard } from "@/components/Dashboard";
import { drop } from "@/motion";
import { DashProvider, useDash } from "@/state";

function Notice() {
  const { notice } = useDash();
  const ref = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (notice) drop(ref.current);
  }, [notice]);
  return (
    <div className="pointer-events-none fixed inset-x-0 top-0 z-40 flex justify-center p-3">
      <p
        ref={ref}
        key={notice?.key}
        role="status"
        aria-live="polite"
        className={
          "max-w-md border border-frame bg-primary px-3 py-2 text-[0.9375rem] text-primary-foreground shadow-[0_2px_0_var(--frame)] " +
          (notice ? "pointer-events-auto" : "sr-only")
        }
      >
        {notice?.text}
      </p>
    </div>
  );
}

export function App() {
  return (
    <DashProvider>
      <TooltipProvider delayDuration={250}>
        <a href="#content" className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-50 focus:bg-background focus:px-3 focus:py-2">
          Skip to the rulebook
        </a>
        <Dashboard />
        <Notice />
      </TooltipProvider>
    </DashProvider>
  );
}
