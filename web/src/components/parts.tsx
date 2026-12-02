import { useEffect, useRef, useState, type ReactNode } from "react";
import { Check, ChevronDown, CircleAlert, CircleX, Plus } from "lucide-react";
import type { HistoryEntry, Rule } from "@/api";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { AddRule } from "./AddRule";
import { DiffList } from "./Diff";
import { InlineText } from "./InlineText";
import { Command, Delta, Proof, Prose, Stone } from "./marks";
import { Preferences, usePageTheme } from "./Preferences";
import { RuleBody, useChanged, useRuleEdit } from "./RuleRow";
import { clock, day, useDash, useRoute } from "@/state";

export const reducedMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Every rule with its number in its group (H1, S1), in rulebook order. */
export function useNumbered(): { rule: Rule; number: string }[] {
  const { data } = useDash();
  return (data?.current?.groups ?? []).flatMap((group) =>
    group.rules.map((rule, position) => ({ rule, number: (group.strength === "must" ? "H" : "S") + (position + 1) })),
  );
}

export function Wordmark() {
  return (
    <span className="flex items-center gap-2.5">
      <Stone className="size-7 text-foreground" />
      <span className="font-display text-[0.9375rem] leading-none font-semibold tracking-[0.22em] uppercase">
        Whet<span className="text-struck">stone</span>
      </span>
    </span>
  );
}

/** Editing or read-only, with how to get an editing tab in the tooltip
 * instead of a band of its own. */
export function ModeBadge() {
  const { editable, readOnlyReason, loading } = useDash();
  if (loading) return null;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span className="label inline-flex h-6 items-center border border-frame px-2 text-foreground" tabIndex={0}>
          {editable ? "Editing" : "Read-only"}
        </span>
      </TooltipTrigger>
      <TooltipContent className="max-w-72">
        {editable
          ? "Edits are drafts in whetstone/rulebook.json until you accept them."
          : (readOnlyReason ?? "This tab can read the rulebook but not edit it.") + " Run wh dash in the repository to open an editing tab."}
      </TooltipContent>
    </Tooltip>
  );
}

export function ShareLink() {
  const route = useRoute();
  const sharing = route === "share";
  return (
    <a
      href={sharing ? "#" : "#share"}
      aria-label={sharing ? "Back to the rulebook" : "Share or import rules"}
      className="label inline-flex h-6 items-center border border-rule px-2 text-foreground hover:border-frame"
    >
      {sharing ? "Rulebook" : "Share / Import"}
    </a>
  );
}

/** The sheet's head: the mark, where the rulebook lives and when it last
 * changed, and the tab's mode. */
export function Header() {
  const { data } = useDash();
  const header = data?.current?.header;
  const last = header?.last_change;
  return (
    <header className="grid grid-cols-1 gap-px border-b border-frame bg-rule sm:grid-cols-[auto_minmax(0,1fr)_auto]">
      <div className="flex items-center bg-background px-4 py-3 sm:pl-6 lg:pl-10">
        <Wordmark />
      </div>
      <div className="flex min-w-0 flex-wrap items-baseline gap-x-4 gap-y-1 bg-background px-4 py-3">
        <span className="font-display text-[1.125rem] font-medium tracking-wide">{header?.project ?? "…"}</span>
        {header ? (
          <code className="bare text-[0.8125rem] text-ink-2">
            {header.branch ?? "detached HEAD"} @ {header.revision?.slice(0, 7) ?? "no commit"}
          </code>
        ) : null}
        {last ? (
          <span className="text-[0.875rem] text-ink-3">
            Changed {day(last.at)} by {last.author}
          </span>
        ) : null}
      </div>
      <div className="flex items-center gap-2 bg-background px-4 py-3 sm:pr-6 lg:pr-10">
        <ModeBadge />
        {data?.current ? <ShareLink /> : null}
      </div>
    </header>
  );
}

/** What needs fixing, one quiet line each. The orange is the mark, not the
 * band. `commands` decides whether each fix shows at once or on request. */
export function Attention({ commands, className = "" }: { commands: "inline" | "toggle"; className?: string }) {
  const { data, focusRule } = useDash();
  const numbered = useNumbered();
  const rulebook = data?.rulebook;
  const health = data?.current?.health;
  const items = [...(health?.items ?? [])];
  if (rulebook?.state === "invalid") {
    items.unshift({ kind: "rulebook", tone: "fail", text: rulebook.detail ?? "The rulebook file cannot be read.", fix: null, detail: [], records: [] });
  }
  if (!items.length) {
    if (!health?.healthy) return null;
    return (
      <p className={"flex items-center gap-2.5 text-[0.9375rem] text-ink-2 " + className}>
        <Check className="size-4 shrink-0 text-foreground" aria-hidden="true" />
        {health.healthy}
      </p>
    );
  }
  const fails = items.filter((item) => item.tone === "fail").length;
  return (
    <section aria-labelledby="attention-title" className={"ink-code " + className}>
      <div className="grid gap-3 border-l-2 border-primary pl-4 sm:grid-cols-[7.5rem_minmax(0,1fr)] sm:gap-x-6">
        <h2 id="attention-title" className="display pt-[0.15rem] text-[0.9375rem] leading-tight font-semibold text-primary">
          To fix <span className="tabular-nums">{items.length}</span>
          <span className="sr-only">{fails ? `, ${fails} failing` : ""}</span>
        </h2>
        <ol className="grid gap-3">
          {items.map((item, index) => (
            <AttentionItem
              key={item.kind + index}
              item={item}
              commands={commands}
              links={item.records.flatMap((id) => numbered.filter((entry) => entry.rule.id === id)).slice(0, 3)}
              open={focusRule}
            />
          ))}
        </ol>
      </div>
    </section>
  );
}

/** One problem: the mark, what is wrong, and the fix on request, the
 * toggle kept in one column so every line ends in the same place. */
function AttentionItem({
  item,
  commands,
  links,
  open,
}: {
  item: { tone: "warn" | "fail"; text: string; fix: string | null; detail: string[] };
  commands: "inline" | "toggle";
  links: { rule: Rule; number: string }[];
  open: (id: string) => void;
}) {
  const [showing, setShowing] = useState(false);
  const extra = item.fix || item.detail.length;
  const Icon = item.tone === "fail" ? CircleX : CircleAlert;
  return (
    <li className="grid grid-cols-[1rem_minmax(0,1fr)] gap-x-3 text-[0.9375rem] leading-[1.5] sm:grid-cols-[1rem_minmax(0,1fr)_6.5rem]">
      <Icon className="mt-[0.2rem] size-4 text-primary" aria-label={item.tone === "fail" ? "Failing" : "To fix"} />
      <div className="min-w-0">
        <Prose text={item.text} />
        {links.map((entry) => (
          <button
            key={entry.rule.id}
            type="button"
            onClick={() => open(entry.rule.id)}
            className="ml-2 cursor-pointer font-display text-[0.8125rem] font-semibold underline decoration-rule underline-offset-4 hover:decoration-foreground"
          >
            {entry.number}
          </button>
        ))}
      </div>
      {commands === "toggle" && extra ? (
        <button
          type="button"
          aria-expanded={showing}
          onClick={() => setShowing(!showing)}
          className="label col-start-2 mt-1 inline-flex h-6 cursor-pointer items-center gap-1 justify-self-start text-foreground hover:text-primary sm:col-start-3 sm:mt-0 sm:justify-self-end"
        >
          {showing ? "Hide fix" : "How to fix"}
          <ChevronDown aria-hidden="true" className={"size-3 transition-transform " + (showing ? "rotate-180" : "")} />
        </button>
      ) : null}
      {commands === "inline" || showing ? (
        <div className="col-start-2 mt-2 grid justify-items-start gap-1.5 sm:col-span-2">
          {item.fix ? <Command text={item.fix} /> : null}
          {item.detail.length ? <Details lines={item.detail} /> : null}
        </div>
      ) : null}
    </li>
  );
}

function Details({ lines }: { lines: string[] }) {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="label inline-flex cursor-pointer items-center gap-1 hover:text-foreground">
        {lines.length} {lines.length === 1 ? "place" : "places"}
        <ChevronDown aria-hidden="true" className={"size-3 transition-transform " + (open ? "rotate-180" : "")} />
      </button>
      {open ? (
        <ul className="mt-1 grid gap-0.5 text-[0.8125rem]">
          {lines.map((line) => (
            <li key={line}>
              <code className="bare text-ink-2">{line}</code>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}

/** The mission as the sheet's statement, with no caption under it. */
export function MissionStatement({ className }: { className: string }) {
  const { data, editable, run } = useDash();
  const mission = data?.current?.mission;
  if (!mission) return null;
  return (
    <InlineText
      as="p"
      editable={editable}
      label="Mission"
      value={mission.statement}
      pending={mission.lifecycle !== "accepted"}
      className={className}
      onSave={async (next) => (await run({ kind: "mission", content: next, rationale: mission.rationale }, "The mission is drafted.")).ok}
    />
  );
}

/** One rule, folded to a line. `cells` is what the line shows beside the
 * statement; opened, it shows the rule's fields with the reference ones
 * folded. */
export function RuleLine({
  rule,
  number,
  grid,
  cells,
  under,
}: {
  rule: Rule;
  number: string;
  /** Grid template for the folded line; number, statement, cells, chevron. */
  grid: string;
  cells?: ReactNode;
  /** Shown under the statement in the folded line. */
  under?: ReactNode;
}) {
  const { editable, showIds, focused } = useDash();
  const [open, setOpen] = useState(false);
  const [retiring, setRetiring] = useState(false);
  const row = useRef<HTMLLIElement>(null);
  const edit = useRuleEdit(rule);
  const changed = useChanged(rule);
  useEffect(() => {
    if (focused?.id !== rule.id) return;
    setOpen(true);
    row.current?.scrollIntoView({ block: "center", behavior: reducedMotion() ? "auto" : "smooth" });
    row.current?.querySelector<HTMLElement>("button[aria-controls]")?.focus({ preventScroll: true });
  }, [focused, rule.id]);
  const panel = "line-" + rule.id.replace(/[^a-z0-9-]/gi, "-");
  const drafted = rule.lifecycle !== "accepted";
  return (
    <li ref={row} className="border-b border-rule last:border-b-0">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={panel}
        onClick={() => {
          setOpen(!open);
          setRetiring(false);
        }}
        className={"group grid w-full cursor-pointer items-baseline gap-x-3 gap-y-1 py-2.5 text-left hover:bg-card/70 " + grid}
      >
        <span className="flex items-center gap-1">
          <span className={"display text-[0.8125rem] font-semibold " + (open ? "text-foreground" : "text-ink-3")}>{number}</span>
          {drafted ? <Delta className="size-3" title={rule.lifecycle === "new" ? "New, not committed" : "Edited, not committed"} /> : null}
        </span>
        <span className="min-w-0">
          <span className={"block text-[1rem] leading-snug " + (changed.has("statement") ? "redline" : "")}>{rule.statement}</span>
          {under}
          {showIds ? <code className="bare mt-0.5 block text-[0.75rem] text-ink-3">{rule.id}</code> : null}
        </span>
        {cells}
        <ChevronDown aria-hidden="true" className={"mt-[0.1875rem] size-4 self-start text-ink-3 transition-transform group-hover:text-foreground " + (open ? "rotate-180" : "")} />
      </button>
      {open ? (
        <div id={panel} className="ink-code mb-4 ml-0 border-l border-frame pl-4 sm:ml-[3.25rem]">
          {editable ? (
            <InlineText
              editable
              label="Rule statement"
              value={rule.statement}
              pending={changed.has("statement")}
              className="mb-3 block text-[1.0625rem] leading-snug font-medium"
              onSave={(next) => edit.save({ content: next }, "The statement is drafted.")}
            />
          ) : null}
          <RuleBody rule={rule} edit={edit} changed={changed} retiring={retiring} setRetiring={setRetiring} tiered />
        </div>
      ) : null}
    </li>
  );
}

/** Where a rule runs, as words. */
export function runsAt(rule: Rule): string {
  const stages = rule.stages.filter((stage) => stage.runs).map((stage) => (stage.key === "ci" ? "CI" : stage.key));
  return stages.length ? stages.join(" · ") : "nowhere yet";
}

const CHECK: Record<string, string> = {
  "a lint": "lint",
  "a formatter": "formatter",
  "a test": "test",
  "a script": "script",
  "a command": "command",
  "a code pattern": "code pattern",
};

export function checkedBy(rule: Rule): string {
  return CHECK[rule.check.label] ?? rule.check.kind;
}

export { Proof };

/** Add rule: the one solid button on the rules, and the form it opens. A
 * principle's "Write a rule for it" opens it pre-filled. */
export function useAddRule() {
  const { editable, composing, compose } = useDash();
  const [adding, setAdding] = useState(false);
  const form = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (composing) setAdding(true);
  }, [composing]);
  useEffect(() => {
    if (composing && adding) form.current?.scrollIntoView({ block: "start", behavior: reducedMotion() ? "auto" : "smooth" });
  }, [composing, adding]);
  const close = () => {
    setAdding(false);
    compose(null);
  };
  const button = editable ? (
    <Button size="sm" variant={adding ? "outline" : "default"} aria-expanded={adding} onClick={() => (adding ? close() : setAdding(true))}>
      <Plus /> Add rule
    </Button>
  ) : null;
  const panel = adding ? (
    <div ref={form} className="mb-4 scroll-mt-4">
      <AddRule key={composing?.key ?? "blank"} onClose={close} />
    </div>
  ) : null;
  return { button, panel };
}

/** A principle no rule serves: what could, and the way to write it. */
export function Unserved({ id, hint, enforcer }: { id: string; hint: string; enforcer: string | null }) {
  const { editable, compose } = useDash();
  return (
    <span className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-[0.875rem] text-ink-2">
      <CircleAlert className="size-3.5 shrink-0 text-primary" aria-label="No rule serves this" />
      <span>No rule serves this yet. {hint}.</span>
      {editable ? (
        <Button variant="outline" size="sm" className="h-7" onClick={() => compose({ serves: id, enforcer })}>
          <Plus /> Write a rule for it
        </Button>
      ) : null}
    </span>
  );
}

/** Commits, one line each; the field-level diff on request. */
export function ChangeLines({ limit }: { limit: number }) {
  const { data } = useDash();
  const history = data?.current?.history ?? [];
  const [all, setAll] = useState(false);
  const shown = all ? history : history.slice(0, limit);
  if (!history.length) return <p className="text-ink-2 italic">No commit has touched the rulebook yet.</p>;
  return (
    <>
      <ol className="border-t border-rule">
        {shown.map((entry) => (
          <ChangeLine key={entry.commit} entry={entry} />
        ))}
      </ol>
      <div className="mt-2 flex flex-wrap items-center gap-4">
        {history.length > shown.length ? (
          <button type="button" onClick={() => setAll(true)} className="label cursor-pointer text-ink-2 hover:text-foreground">
            All {history.length} changes
          </button>
        ) : null}
        <a href="/api/trail.tsv" download className="label text-ink-2 hover:text-foreground">
          Decision trail (TSV)
        </a>
      </div>
    </>
  );
}

function ChangeLine({ entry }: { entry: HistoryEntry }) {
  const [open, setOpen] = useState(false);
  const panel = "change-" + entry.short;
  return (
    <li className="border-b border-rule">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={panel}
        onClick={() => setOpen(!open)}
        className="group grid w-full cursor-pointer grid-cols-[minmax(0,1fr)_1rem] items-baseline gap-x-3 py-2 text-left hover:bg-card/70 sm:grid-cols-[6.5rem_minmax(0,1fr)_auto_1rem]"
      >
        <span className="hidden text-[0.875rem] text-ink-3 tabular-nums sm:block">{day(entry.at)}</span>
        <span className="min-w-0 truncate text-[0.9375rem]">{entry.subject}</span>
        <span className="hidden text-[0.875rem] text-ink-3 sm:block">
          {entry.author} · <code className="bare text-[0.75rem]">{entry.short.slice(0, 7)}</code>
        </span>
        <ChevronDown aria-hidden="true" className={"mt-[0.1875rem] size-4 self-start text-ink-3 transition-transform group-hover:text-foreground " + (open ? "rotate-180" : "")} />
      </button>
      {open ? (
        <div id={panel} className="ink-code grid gap-3 pb-4 sm:pl-[7.25rem]">
          <p className="text-[0.875rem] text-ink-3 sm:hidden">
            {day(entry.at)} {clock(entry.at)} · {entry.author} · <code className="bare">{entry.short.slice(0, 7)}</code>
          </p>
          <p className="text-[0.875rem] text-ink-2">
            <Prose text={entry.summary} />
          </p>
          {entry.readable ? <DiffList changes={entry.changes} /> : null}
        </div>
      ) : null}
    </li>
  );
}

/** The foot of the sheet: what the page is, and the page's preferences. */
export function Foot({ className = "" }: { className?: string }) {
  const { data } = useDash();
  const [theme, setTheme] = usePageTheme();
  const revision = data?.current?.header.revision?.slice(0, 7);
  return (
    <footer className={"flex flex-wrap items-center justify-between gap-x-6 gap-y-3 border-t border-rule text-[0.8125rem] text-ink-3 " + className}>
      <span className="ink-code">
        This page is <code>whetstone/rulebook.json</code>
        {revision ? (
          <>
            {" "}
            at <code>{revision}</code>
          </>
        ) : null}
        . Agents read it with <code>wh dash --json</code>.
      </span>
      <Preferences theme={theme} setTheme={setTheme} />
    </footer>
  );
}
