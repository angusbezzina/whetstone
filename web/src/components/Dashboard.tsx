import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ChevronDown, Plus } from "lucide-react";
import type { Principle, Rule } from "@/api";
import { Button } from "@/components/ui/button";
import { drift, plotSheet } from "@/motion";
import { day, useDash, useRoute } from "@/state";
import { StartingSet, SuggestionRow } from "./AddRule";
import { Command, Delta } from "./marks";
import {
  Attention,
  ChangeLines,
  Foot,
  Header,
  MissionStatement,
  Proof,
  RuleLine,
  Unserved,
  checkedBy,
  runsAt,
  useAddRule,
  useNumbered,
} from "./parts";
import { PendingBar } from "./PendingBar";
import { OwnPrinciple, Strict } from "./PrincipleForms";
import { Setup } from "./Setup";
import { ShareRules } from "./Share";

/** The rulebook page: the mission and the principles up front, each
 * principle one line with a tally of its rules' proofs; opening it shows
 * those rules. The tally counts proofs as `wh` reported them and blends
 * nothing: only proven counts. */

type Numbered = { rule: Rule; number: string };

const COLUMNS = ["1", "2", "3", "4", "5", "6"];
const ROWS = ["A", "B", "C", "D"];
const GUTTER = "px-4 sm:px-6 lg:px-10";

/** The drawing frame: an outer edge, zone ticks in the margin that drift
 * now and then, and the sheet inside it. */
function Sheet({ children }: { children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (root.current) plotSheet(root.current);
  }, []);
  useEffect(() => (root.current ? drift(root.current) : undefined), []);
  const ticks = (zones: string[], place: string, line: string) => (
    <div aria-hidden="true" className={"pointer-events-none absolute hidden lg:grid " + place}>
      {zones.map((zone) => (
        <span key={zone} data-zone={zone} className={"label flex items-center justify-center " + line}>
          {zone}
        </span>
      ))}
    </div>
  );
  return (
    <div ref={root} className="relative mx-auto max-w-[84rem] bg-background lg:p-6">
      {(["top", "bottom", "left", "right"] as const).map((edge) => (
        <span
          key={edge}
          data-edge={edge}
          aria-hidden="true"
          className={
            "pointer-events-none absolute bg-frame " +
            {
              top: "inset-x-0 top-0 h-px origin-left",
              bottom: "inset-x-0 bottom-0 h-px origin-right",
              left: "inset-y-0 left-0 w-px origin-top",
              right: "inset-y-0 right-0 w-px origin-bottom",
            }[edge]
          }
        />
      ))}
      {ticks(COLUMNS, "inset-x-6 top-0 h-6 grid-cols-6", "border-l border-rule first:border-l-0")}
      {ticks(COLUMNS, "inset-x-6 bottom-0 h-6 grid-cols-6", "border-l border-rule first:border-l-0")}
      {ticks(ROWS, "inset-y-6 left-0 w-6 grid-rows-4", "border-t border-rule first:border-t-0")}
      {ticks(ROWS, "inset-y-6 right-0 w-6 grid-rows-4", "border-t border-rule first:border-t-0")}
      <div className="relative border-frame lg:border">{children}</div>
    </div>
  );
}

/** How many of a principle's rules `wh` last reported proven. Failing
 * rules are named beside it. */
function Tally({ rules }: { rules: Numbered[] }) {
  const proven = rules.filter(({ rule }) => rule.proof?.state === "proven").length;
  const failing = rules.filter(({ rule }) => rule.proof?.state === "failing").length;
  const box = "col-start-2 mt-2 flex items-baseline gap-2 sm:col-start-auto sm:mt-0 sm:justify-end";
  if (!rules.length) {
    return (
      <span className={box}>
        <span className="label">No rule yet</span>
      </span>
    );
  }
  const spoken = `${proven} of ${rules.length} ${rules.length === 1 ? "rule" : "rules"} proven${failing ? `, ${failing} failing` : ""}`;
  return (
    <span className={box} aria-label={spoken}>
      {failing ? (
        <span className="label text-primary" aria-hidden="true">
          {failing} failing
        </span>
      ) : null}
      <span className="font-display text-[1.375rem] leading-none font-medium tabular-nums" aria-hidden="true">
        {proven}
        <span className="text-ink-3">/{rules.length}</span>
      </span>
      <span className="label" aria-hidden="true">
        proven
      </span>
    </span>
  );
}

const RULE_GRID = "grid-cols-[2.5rem_minmax(0,1fr)_1rem] sm:grid-cols-[2.5rem_minmax(0,1fr)_4rem_1rem]";

function Rules({ rules }: { rules: Numbered[] }) {
  return (
    <ul className="border-t border-rule">
      {rules.map(({ rule, number }) => (
        <RuleLine
          key={rule.id}
          rule={rule}
          number={number}
          grid={RULE_GRID}
          under={
            <span className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-[0.875rem] text-ink-3">
              <Proof state={rule.proof?.state} />
              <span>
                {checkedBy(rule)}, at {runsAt(rule)}
              </span>
              <span className="label sm:hidden">{rule.strength}</span>
            </span>
          }
          cells={
            <span className={"label hidden sm:block sm:justify-self-end " + (rule.strength === "must" ? "text-foreground" : "")}>{rule.strength}</span>
          }
        />
      ))}
    </ul>
  );
}

/** Rewording and retiring a principle, each drafted through `wh change`
 * with the command shown beside it. */
function PrincipleTools({ principle }: { principle: Principle }) {
  const { run } = useDash();
  const [mode, setMode] = useState<"reword" | "retire" | null>(null);
  const [text, setText] = useState("");
  const field = "h-8 border border-input bg-background px-2 text-[0.9375rem]";
  const open = (next: "reword" | "retire") => {
    setMode(mode === next ? null : next);
    setText(next === "reword" ? principle.statement : "");
  };
  return (
    <div className="mt-4">
      <span className="flex flex-wrap gap-2">
        <Button variant="ghost" size="sm" className="-ml-3 h-7 text-ink-2" aria-expanded={mode === "reword"} onClick={() => open("reword")}>
          Reword
        </Button>
        <Button variant="ghost" size="sm" className="h-7 text-ink-2" aria-expanded={mode === "retire"} onClick={() => open("retire")}>
          Retire
        </Button>
      </span>
      {mode ? (
        <div className="mt-2 grid max-w-[44rem] gap-2 border border-frame p-3">
          <label htmlFor={`${mode}-${principle.id}`} className="label">
            {mode === "reword" ? "Principle" : "Why retire it (required)"}
          </label>
          <input id={`${mode}-${principle.id}`} value={text} onChange={(event) => setText(event.target.value)} className={field} />
          {mode === "retire" && principle.commands.retire ? <Command text={principle.commands.retire} /> : null}
          <span className="flex gap-2">
            <Button
              size="sm"
              variant={mode === "retire" ? "destructive" : "default"}
              disabled={!text.trim() || (mode === "reword" && text.trim() === principle.statement)}
              onClick={async () => {
                const outcome =
                  mode === "reword"
                    ? await run(
                        {
                          kind: "principle",
                          record_id: principle.id,
                          content: text.trim(),
                          rationale: principle.edit.rationale,
                          definition: principle.edit.definition,
                        },
                        "The principle is drafted.",
                      )
                    : await run({ retire: principle.id, rationale: text.trim() }, `${principle.id} is retired in the draft.`);
                if (outcome.ok) setMode(null);
              }}
            >
              {mode === "reword" ? "Save draft" : "Retire this principle"}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => setMode(null)}>
              Cancel
            </Button>
          </span>
        </div>
      ) : null}
    </div>
  );
}

/** A principle folded to its statement and tally; opened, its rules. A
 * link to one of its rules opens it. */
function PrincipleRow({ index, title, rules, principle }: { index: string; title: string; rules: Numbered[]; principle?: Principle }) {
  const { focused, editable, showIds } = useDash();
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (focused && rules.some(({ rule }) => rule.id === focused.id)) setOpen(true);
  }, [focused, rules]);
  const panel = "principle-" + index;
  const drafted = principle && principle.lifecycle !== "accepted";
  return (
    <li className="border-b border-rule">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={panel}
        onClick={() => setOpen(!open)}
        className="group grid w-full cursor-pointer grid-cols-[2.5rem_minmax(0,1fr)_1rem] items-baseline gap-x-3 py-5 text-left sm:grid-cols-[2.5rem_minmax(0,1fr)_11rem_1rem] sm:gap-x-4"
      >
        <span className="flex items-center gap-1">
          <span className={"display text-[0.875rem] font-semibold group-hover:text-foreground " + (open ? "text-primary" : "text-ink-3")}>{index}</span>
          {drafted ? <Delta className="size-3" title="Drafted, not committed" /> : null}
        </span>
        <span className="min-w-0">
          <span className="block text-[1.1875rem] leading-snug font-medium sm:text-[1.3125rem]">{title}</span>
          {showIds && principle ? <code className="bare mt-0.5 block text-[0.75rem] text-ink-3">{principle.id}</code> : null}
          {!open && rules.length ? (
            <span className="mt-1.5 block text-[0.875rem] text-ink-3">Rules {rules.map(({ number }) => number).join(" · ")}</span>
          ) : null}
        </span>
        <Tally rules={rules} />
        <ChevronDown
          aria-hidden="true"
          className={
            "mt-1.5 size-4 self-start text-ink-3 transition-transform group-hover:text-foreground max-sm:col-start-3 max-sm:row-start-1 " +
            (open ? "rotate-180" : "")
          }
        />
      </button>
      {open ? (
        <div id={panel} className="pb-6 sm:pl-[3.5rem]">
          {rules.length ? (
            <Rules rules={rules} />
          ) : principle ? (
            <Unserved id={principle.id} hint={principle.hint} enforcer={principle.enforcer_hint} />
          ) : null}
          {editable && principle ? <PrincipleTools principle={principle} /> : null}
        </div>
      ) : null}
    </li>
  );
}

function Principles() {
  const { data, editable } = useDash();
  const numbered = useNumbered();
  const principles = data?.current?.principles ?? [];
  const offered = (data?.current?.suggestions ?? []).filter((suggestion) => suggestion.kind === "principle");
  const add = useAddRule();
  const [writing, setWriting] = useState(false);
  const [adopting, setAdopting] = useState(false);
  const loose = numbered.filter((entry) => !principles.some((principle) => principle.served_by.includes(entry.rule.id)));
  return (
    <section aria-labelledby="principles-title">
      <div className="mb-1 flex flex-wrap items-end justify-between gap-3">
        <h2 id="principles-title" className="display text-[1.25rem] leading-none font-semibold">
          {principles.length ? "Principles" : "Rules"}
        </h2>
        {add.button}
      </div>
      {add.panel}
      <ol className="border-t border-frame">
        {principles.map((principle, index) => (
          <PrincipleRow
            key={principle.id}
            index={String(index + 1)}
            title={principle.statement}
            principle={principle}
            rules={numbered.filter((entry) => principle.served_by.includes(entry.rule.id))}
          />
        ))}
        {loose.length ? <PrincipleRow index="–" title={principles.length ? "Rules that serve no principle" : "Every rule"} rules={loose} /> : null}
      </ol>
      {!principles.length && !loose.length ? (
        <p className="py-4 text-ink-2 italic">No principle and no rule yet. Nothing here stops a commit or a push.</p>
      ) : null}
      {!principles.length ? (
        <div className="mt-3 grid justify-items-start gap-3">
          <p className="text-[0.9375rem] text-ink-2">Without principles the rules stand on the mission alone.</p>
          <StartingSet />
        </div>
      ) : null}
      {editable ? (
        <div className="mt-3 flex flex-wrap gap-2">
          <Button variant="ghost" size="sm" className="-ml-3" aria-expanded={writing} onClick={() => setWriting(!writing)}>
            <Plus /> {writing ? "Close" : "Write your own principle"}
          </Button>
          {offered.length ? (
            <Button variant="ghost" size="sm" aria-expanded={adopting} onClick={() => setAdopting(!adopting)}>
              <Plus /> {adopting ? "Done adopting" : "Adopt a principle"}
            </Button>
          ) : null}
        </div>
      ) : null}
      {writing ? <OwnPrinciple done={() => setWriting(false)} /> : null}
      {adopting ? (
        <ul className="mt-2 border-t border-rule">
          {offered.map((suggestion) => (
            <SuggestionRow key={suggestion.id} suggestion={suggestion} />
          ))}
        </ul>
      ) : null}
      {principles.length ? (
        <div className="mt-3 empty:hidden">
          <Strict />
        </div>
      ) : null}
    </section>
  );
}

/** A section folded to its heading and one line of what it holds. */
function Fold({ id, title, summary, children }: { id: string; title: string; summary: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <section aria-labelledby={id + "-title"}>
      <h2 id={id + "-title"}>
        <button
          type="button"
          aria-expanded={open}
          aria-controls={id + "-list"}
          onClick={() => setOpen(!open)}
          className="group flex w-full cursor-pointer flex-wrap items-baseline gap-x-3 border-t border-frame py-4 text-left"
        >
          <span className="display text-[1.25rem] leading-none font-semibold">{title}</span>
          <span className="text-[0.875rem] text-ink-3">{summary}</span>
          <ChevronDown
            aria-hidden="true"
            className={"ml-auto size-4 self-center text-ink-3 transition-transform group-hover:text-foreground " + (open ? "rotate-180" : "")}
          />
        </button>
      </h2>
      {open ? <div id={id + "-list"}>{children}</div> : null}
    </section>
  );
}

function Retired() {
  const { data } = useDash();
  const retired = data?.current?.retired ?? [];
  if (!retired.length) return null;
  return (
    <Fold id="retired" title="Retired" summary={`${retired.length} ${retired.length === 1 ? "rule" : "rules"} taken out, with the reason`}>
      <ul className="border-t border-rule">
        {retired.map((entry) => (
          <li key={entry.id} className="grid gap-1 border-b border-rule py-2.5 sm:grid-cols-[minmax(0,16rem)_minmax(0,1fr)] sm:gap-4">
            <code className="del bare text-[0.8125rem]">{entry.id}</code>
            <span className="text-[0.9375rem]">
              {entry.reason}
              {entry.retired_in ? (
                <span className="ml-2 text-[0.875rem] text-ink-3">
                  {day(entry.retired_in.at)} · {entry.retired_in.author}
                </span>
              ) : null}
            </span>
          </li>
        ))}
      </ul>
    </Fold>
  );
}

function Changes() {
  const { data } = useDash();
  const history = data?.current?.history ?? [];
  return (
    <Fold
      id="changes"
      title="Changelog"
      summary={`${history.length} ${history.length === 1 ? "change" : "changes"}${history[0] ? `, last on ${day(history[0].at)} by ${history[0].author}` : ""}`}
    >
      <ChangeLines limit={8} />
    </Fold>
  );
}

function Rulebook() {
  return (
    <div className={"grid gap-12 py-10 lg:py-14 " + GUTTER}>
      <section aria-label="Mission">
        <span className="label">Mission</span>
        <MissionStatement className="mt-3 block max-w-[62rem] text-[1.625rem] leading-[1.22] font-medium text-pretty sm:text-[2rem] lg:text-[2.375rem]" />
      </section>
      <Principles />
      <div>
        <Retired />
        <Changes />
      </div>
    </div>
  );
}

export function Dashboard() {
  const { data, error, loading } = useDash();
  const route = useRoute();
  const page = data?.current;
  const rulebook = page && route === "rulebook" && !page.setup;
  return (
    <div className="min-h-screen lg:p-8">
      <Sheet>
        <Header />
        {page && route !== "share" ? <PendingBar /> : null}
        {rulebook ? <Attention commands="toggle" className={"border-b border-rule py-3 " + GUTTER} /> : null}
        <main id="content" tabIndex={-1} className="outline-none">
          {loading ? (
            <p className={"py-16 text-ink-3 italic " + GUTTER}>Reading the rulebook…</p>
          ) : !page ? (
            <div className={"py-16 " + GUTTER}>
              <p className="text-[1.25rem]">The rulebook could not be read, so nothing here is claimed.</p>
              <p className="mt-2 text-ink-2">{error}</p>
            </div>
          ) : route === "share" ? (
            <ShareRules />
          ) : page.setup ? (
            <Setup />
          ) : (
            <Rulebook />
          )}
        </main>
        <Foot className={"py-3 " + GUTTER} />
      </Sheet>
    </div>
  );
}
