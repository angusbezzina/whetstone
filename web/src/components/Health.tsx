import { Check, ChevronDown, CircleAlert, CircleX } from "lucide-react";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { useDash } from "@/state";
import { Command, Prose } from "./marks";

/** A strip that needs attention, one line per problem: the gates, the CI check, the file, coverage. A
 * single line says so when nothing is wrong. */
export function Health() {
  const { data, focusRule } = useDash();
  const ruleIds = new Set((data?.current?.groups ?? []).flatMap((group) => group.rules.map((rule) => rule.id)));
  const rulebook = data?.rulebook;
  const health = data?.current?.health;
  const items = [...(health?.items ?? [])];
  if (rulebook?.state === "invalid") {
    items.unshift({ kind: "rulebook", tone: "fail", text: rulebook.detail ?? "The rulebook file cannot be read.", fix: null, detail: [], records: [] });
  }
  if (!items.length && !health?.healthy) return null;
  return (
    <section
      aria-label={items.length ? undefined : "Health"}
      aria-labelledby={items.length ? "health-title" : undefined}
      className={
        items.length
          ? "alert grid gap-x-8 gap-y-2 border-b border-frame bg-primary px-4 py-3 text-primary-foreground sm:px-6 lg:grid-cols-[13rem_minmax(0,1fr)]"
          : "border-b border-rule px-4 py-2 sm:px-6"
      }
    >
      {items.length ? (
        <div>
          <h2 id="health-title" className="display text-[1.125rem] leading-tight font-semibold">
            Needs attention <span className="font-normal">({items.length})</span>
          </h2>
          <p className="mt-1.5 text-[0.8125rem] leading-snug">Until these are fixed, the rules are not enforced everywhere they should be.</p>
        </div>
      ) : null}
      {items.length ? (
        <ul className="grid grid-cols-[minmax(0,1fr)] content-center gap-1.5">
          {items.map((item, index) => (
            <li key={item.kind + index}>
              <Collapsible>
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[0.9375rem]">
                  {item.tone === "fail" ? (
                    <CircleX className="size-4 shrink-0" aria-label="Problem" />
                  ) : (
                    <CircleAlert className="size-4 shrink-0" aria-label="Warning" />
                  )}
                  <span className="min-w-0 flex-1 basis-48">
                    <Prose text={item.text} />
                  </span>
                  {item.records.filter((id) => ruleIds.has(id)).slice(0, 3).map((id) => (
                    <button
                      key={id}
                      type="button"
                      onClick={() => focusRule(id)}
                      className="cursor-pointer font-mono text-[0.75rem] underline underline-offset-4"
                      aria-label={`Open ${id}`}
                    >
                      {id}
                    </button>
                  ))}
                  {item.fix ? <Command text={item.fix} /> : null}
                  {item.detail.length ? (
                    <CollapsibleTrigger className="group label inline-flex cursor-pointer items-center gap-1 underline-offset-4 hover:underline">
                      {item.detail.length} {item.detail.length === 1 ? "detail" : "details"}
                      <ChevronDown className="size-3 transition-transform group-data-[state=open]:rotate-180" />
                    </CollapsibleTrigger>
                  ) : null}
                </div>
                {item.detail.length ? (
                  <CollapsibleContent>
                    <ul className="mt-1 mb-1 ml-7 grid gap-0.5 text-[0.8125rem]">
                      {item.detail.map((line) => (
                        <li key={line}>
                          <code>{line}</code>
                        </li>
                      ))}
                    </ul>
                  </CollapsibleContent>
                ) : null}
              </Collapsible>
            </li>
          ))}
        </ul>
      ) : (
        <p className="flex items-center gap-3 text-[0.9375rem] text-ink-2">
          <Check className="size-4 shrink-0 text-foreground" aria-hidden="true" />
          {health?.healthy}
        </p>
      )}
    </section>
  );
}
