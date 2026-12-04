import { useLayoutEffect, useRef, useState } from "react";
import { ChevronDown } from "lucide-react";
import type { Enforcer, Example, Rule, RuleDefinition } from "@/api";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { gatePass } from "@/motion";
import { day, useDash } from "@/state";
import { InlineText } from "./InlineText";
import { Command, Field, Proof } from "./marks";

const ACTION: Record<string, string> = {
  added: "Added",
  changed: "Changed",
  retired: "Retired",
  reinstated: "Reinstated",
  removed: "Removed",
};
const FIELD: Record<string, string> = {
  statement: "statement",
  rationale: "why",
  strength: "strength",
  enforcer: "check",
  paths: "paths",
  exclude: "excluded paths",
  mode: "mode",
  batch: "batching",
  examples: "examples",
  source: "source",
  sweep: "sweep class",
  sweep_priority: "priority",
  sweep_unsure: "unsure areas",
};

function Stages({ rule, pass }: { rule: Rule; pass?: boolean }) {
  const root = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    if (pass && root.current) gatePass(root.current);
  }, [pass]);
  return (
    <span
      ref={root}
      className="relative inline-flex gap-2.5"
      aria-label={"Runs at " + rule.stages.filter((stage) => stage.runs).map((stage) => stage.label).join(", ")}
    >
      {rule.stages.map((stage) => (
        <span key={stage.key} className="stage" data-runs={stage.runs} data-stage>
          {stage.label}
        </span>
      ))}
      {pass ? <span data-gate-line aria-hidden="true" className="pointer-events-none absolute inset-x-0 -bottom-1.5 h-px origin-left scale-x-0 bg-primary" /> : null}
    </span>
  );
}

const SWEEPS = [
  { value: "discuss", label: "Discuss before fixing" },
  { value: "confirm_first", label: "Fix once a person approves" },
  { value: "draft_pr", label: "Fix as a draft PR" },
  { value: "merge", label: "Merge the fix" },
] as const;

const KINDS: { kind: Enforcer["kind"]; label: string }[] = [
  { kind: "lint", label: "Lint" },
  { kind: "formatter", label: "Formatter" },
  { kind: "test", label: "Test" },
  { kind: "validator", label: "Script" },
  { kind: "ast", label: "Code pattern" },
];

function retarget(kind: Enforcer["kind"], from: Enforcer): Enforcer {
  if (kind === from.kind) return from;
  const text = "command" in from ? from.command : "tool" in from ? from.tool : "query" in from ? from.query : "";
  switch (kind) {
    case "lint":
      return { kind, tool: text, code: "" };
    case "formatter":
      return { kind, tool: text };
    case "test":
    case "validator":
      return { kind, command: text };
    case "ast":
      return { kind, query: text, language: "rust" };
    case "rubric":
      return { kind, scope: text, criteria: [] };
  }
}

/** Writes one field of a rule as a draft; a check that cannot run here is
 * offered again without validation. */
export function useRuleEdit(rule: Rule) {
  const { run } = useDash();
  const [refusal, setRefusal] = useState<{ lines: string[]; retry: () => Promise<boolean> } | null>(null);
  const base = rule.edit.definition as RuleDefinition;
  const save = async (
    patch: { content?: string; rationale?: string; definition?: Partial<RuleDefinition> },
    success: string,
    allowUnvalidated = false,
  ): Promise<boolean> => {
    const outcome = await run(
      {
        kind: "rule",
        record_id: rule.id,
        content: patch.content ?? rule.statement,
        rationale: patch.rationale ?? rule.rationale,
        definition: { ...base, ...patch.definition },
        allow_unvalidated: allowUnvalidated || undefined,
      },
      success,
    );
    if (outcome.ok) {
      setRefusal(null);
      return true;
    }
    if (outcome.needsInput) {
      setRefusal({
        lines: outcome.response?.blocking_questions.length ? outcome.response.blocking_questions : [outcome.error ?? "The change was refused."],
        retry: () => save(patch, success, true),
      });
    }
    return false;
  };
  return { save, refusal, dismiss: () => setRefusal(null) };
}

function Retire({ rule, onDone }: { rule: Rule; onDone: () => void }) {
  const { run } = useDash();
  const [why, setWhy] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <form
      className="grid gap-2 border-t border-rule pt-3"
      onSubmit={async (event) => {
        event.preventDefault();
        setBusy(true);
        const outcome = await run({ retire: rule.id, rationale: why.trim() }, "Retired as a draft. Its reason stays in the rulebook.");
        setBusy(false);
        if (outcome.ok) onDone();
      }}
    >
      <label htmlFor={"retire-" + rule.id} className="label">
        Why retire it? The reason stays in the rulebook and the commit.
      </label>
      <Textarea id={"retire-" + rule.id} value={why} onChange={(e) => setWhy(e.target.value)} rows={2} required />
      {rule.commands.retire ? <Command text={rule.commands.retire} /> : null}
      <div className="flex gap-2">
        <Button type="submit" variant="destructive" disabled={busy || !why.trim()}>
          {busy ? "Retiring…" : "Retire this rule"}
        </Button>
        <Button type="button" variant="ghost" onClick={onDone}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

function Detail({ rule, edit, changed, tiered = false }: { rule: Rule; edit: ReturnType<typeof useRuleEdit>; changed: Set<string>; tiered?: boolean }) {
  const { showIds, editable, data } = useDash();
  const principles = data?.current?.principles ?? [];
  const definition = rule.edit.definition as RuleDefinition;
  const enforcer = definition.enforcer;
  const saveEnforcer = (next: Partial<Record<string, string>>) =>
    edit.save({ definition: { enforcer: { ...enforcer, ...next } as Enforcer } }, "The check is drafted.");
  const mono = "font-mono text-[0.8125rem] break-all";
  const reference = (
    <>
      <Field label="Source">
        <span>
          {rule.source.label}
          {rule.source.reference && !rule.serves ? <code className="ml-2 text-[0.8125rem] text-ink-3">{rule.source.reference}</code> : null}
        </span>
      </Field>
      <Field label="History">
        {rule.history.length ? (
          <ol className="grid gap-1.5">
            {rule.history.map((event) => (
              <li key={event.commit} className="grid gap-x-3 text-[0.9375rem] sm:grid-cols-[6.5rem_1fr]">
                <span className="text-ink-3">{day(event.at)}</span>
                <span>
                  <span className="label mr-2 text-foreground">{ACTION[event.action]}</span>
                  {event.fields.length ? <span className="text-ink-2">{event.fields.map((field) => FIELD[field.field] ?? field.field).join(", ")} · </span> : null}
                  {event.author} <code className="bare ml-1 text-[0.75rem] text-ink-3">{event.short.slice(0, 7)}</code>
                  <span className="block text-[0.875rem] text-ink-3 italic">{event.subject}</span>
                </span>
              </li>
            ))}
          </ol>
        ) : (
          <span className="text-ink-3 italic">Not committed yet; it is a draft.</span>
        )}
      </Field>
      {showIds ? (
        <Field label="Id · digest">
          <code className="bare text-[0.75rem] break-all text-ink-3">
            {rule.id} · {rule.digest}
          </code>
        </Field>
      ) : null}
      <Field label="In a terminal">
        <span className="grid justify-items-start gap-1">
          {Object.entries(rule.commands)
            .filter(([action]) => action !== "retire")
            .map(([action, command]) => (
              <Command key={action} text={command} />
            ))}
        </span>
      </Field>
    </>
  );
  const body = (
    <dl className="grid gap-3">
      <Field label="Why">
        <InlineText
          as="p"
          editable={editable}
          label="Why this rule exists"
          value={rule.rationale}
          pending={changed.has("rationale")}
          multiline
          className="max-w-[68ch] text-[1.0625rem] leading-relaxed"
          onSave={(next) => edit.save({ rationale: next }, "The rationale is drafted.")}
        />
      </Field>
      <Field label="Checked by">
        <div className="grid justify-items-start gap-1.5">
          {editable ? (
            <ToggleGroup
              type="single"
              value={enforcer.kind}
              onValueChange={(kind) => kind && kind !== enforcer.kind && edit.save({ definition: { enforcer: retarget(kind as Enforcer["kind"], enforcer) } }, "The check is drafted.")}
              className="flex-wrap justify-start gap-0"
              aria-label="How the rule is checked"
            >
              {KINDS.map((kind) => (
                <ToggleGroupItem
                  key={kind.kind}
                  value={kind.kind}
                  className="h-7 border border-rule px-2 font-display text-[0.6875rem] tracking-[0.06em] uppercase data-[state=on]:border-frame data-[state=on]:bg-foreground data-[state=on]:text-background"
                >
                  {kind.label}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
          ) : (
            <span>
              {rule.check.label[0].toUpperCase() + rule.check.label.slice(1)}
              {rule.check.language ? <span className="text-ink-3"> over {rule.check.language}</span> : null}
            </span>
          )}
          {!editable ? (
            <Command text={rule.check.command} />
          ) : enforcer.kind === "lint" ? (
            <span className="flex flex-wrap items-baseline gap-x-2">
              <InlineText editable label="Lint command" value={enforcer.tool} pending={changed.has("enforcer")} className={mono} onSave={(tool) => saveEnforcer({ tool })} />
              <span className="label">code</span>
              <InlineText editable label="Lint code" value={enforcer.code} pending={changed.has("enforcer")} className={mono} onSave={(code) => saveEnforcer({ code })} />
            </span>
          ) : enforcer.kind === "formatter" ? (
            <InlineText editable label="Formatter check command" value={enforcer.tool} pending={changed.has("enforcer")} className={mono} onSave={(tool) => saveEnforcer({ tool })} />
          ) : enforcer.kind === "ast" ? (
            <span className="grid gap-1">
              <InlineText editable label="Tree-sitter query" value={enforcer.query} pending={changed.has("enforcer")} className={mono} onSave={(query) => saveEnforcer({ query })} />
              <span className="flex items-baseline gap-2">
                <span className="label">over</span>
                <InlineText editable label="Language" value={enforcer.language ?? ""} placeholder="language" className={mono} onSave={(language) => saveEnforcer({ language })} />
              </span>
            </span>
          ) : enforcer.kind === "rubric" ? (
            <span className={mono}>
              {enforcer.scope} · {enforcer.criteria.length} criteria, judged by the host
            </span>
          ) : (
            <InlineText editable label="Command" value={enforcer.command} pending={changed.has("enforcer")} className={mono} onSave={(command) => saveEnforcer({ command })} />
          )}
        </div>
      </Field>
      <Field label="Applies to">
        {editable ? (
          <InlineText
            editable
            label="Paths the rule applies to, comma separated"
            value={rule.paths.join(", ")}
            placeholder="The whole repository"
            pending={changed.has("paths")}
            className={mono}
            onSave={(next) =>
              edit.save(
                { definition: { paths: next.split(/[\n,]/).map((path) => path.trim()).filter(Boolean) } },
                "The paths are drafted.",
              )
            }
          />
        ) : rule.paths.length ? (
          <span className="flex flex-wrap gap-1.5">
            {rule.paths.map((path) => (
              <code key={path} className="bare border border-rule bg-card px-1.5 text-[0.8125rem]">
                {path}
              </code>
            ))}
          </span>
        ) : (
          <span className="text-ink-2">The whole repository</span>
        )}
        {editable ? (
          <span className="mt-1 flex flex-wrap items-baseline gap-1.5 text-[0.875rem] text-ink-2">
            except
            <InlineText
              editable
              label="Paths the rule never applies to, comma separated; none for nothing"
              value={definition.exclude == null ? "" : definition.exclude.length ? definition.exclude.join(", ") : "none"}
              placeholder="generated code (the default)"
              pending={changed.has("exclude")}
              className={mono}
              onSave={(next) => {
                const trimmed = next.trim();
                const exclude = trimmed === "" ? null : trimmed === "none" ? [] : trimmed.split(/[\n,]/).map((path) => path.trim()).filter(Boolean);
                return edit.save({ definition: { exclude } }, "The excluded paths are drafted.");
              }}
            />
          </span>
        ) : rule.exclude.length ? (
          <span className="mt-1 flex flex-wrap items-baseline gap-1.5 text-[0.875rem] text-ink-2">
            except
            {rule.exclude.map((path) => (
              <code key={path} className="bare border border-rule bg-card px-1.5 text-[0.8125rem]">
                {path}
              </code>
            ))}
          </span>
        ) : null}
      </Field>
      <Field label="Runs at">
        <Stages rule={rule} pass />
        <span className="ml-3 text-[0.875rem] text-ink-3">
          {rule.mode === "change" ? "on the change since the base only, " : ""}
          {rule.strength === "must" ? "and fails the gate on a violation" : "and reports, never blocks"}
        </span>
        {editable ? (
          <span className="mt-2 flex flex-wrap items-center gap-2">
            <span className="label">Checks</span>
            <Choice
              label="What the rule checks"
              value={rule.mode}
              changed={changed.has("mode")}
              options={[
                { value: "tree", label: "Every file in scope" },
                { value: "change", label: "Only a change" },
              ]}
              onChange={(mode) => edit.save({ definition: { mode: mode as RuleDefinition["mode"] } }, "The mode is drafted.")}
            />
          </span>
        ) : null}
      </Field>
      {rule.strength === "should" ? (
        <Field label="When broken">
          {editable ? (
            <div className="grid justify-items-start gap-2">
              <ToggleGroup
                type="single"
                value={rule.sweep.class}
                onValueChange={(value) => value && value !== rule.sweep.class && edit.save({ definition: { sweep: value === "discuss" ? null : (value as RuleDefinition["sweep"]) } }, "The sweep class is drafted.")}
                className={"flex-wrap justify-start gap-0 " + (changed.has("sweep") ? "redline" : "")}
                aria-label="What an agent may do when the rule is broken"
              >
                {SWEEPS.map((sweep) => (
                  <ToggleGroupItem key={sweep.value} value={sweep.value} className="h-7 border border-rule px-2 font-serif text-[0.875rem] data-[state=on]:border-frame data-[state=on]:bg-foreground data-[state=on]:text-background">
                    {sweep.label}
                  </ToggleGroupItem>
                ))}
              </ToggleGroup>
              <span className="flex items-center gap-2">
                <span className="label">Priority</span>
                <ToggleGroup
                  type="single"
                  value={String(rule.sweep.priority)}
                  onValueChange={(value) => value && Number(value) !== rule.sweep.priority && edit.save({ definition: { sweep_priority: value === "2" ? null : Number(value) } }, "The priority is drafted.")}
                  className={"gap-0 " + (changed.has("sweep_priority") ? "redline" : "")}
                  aria-label="Sweep priority, 0 most urgent"
                >
                  {[0, 1, 2, 3, 4].map((priority) => (
                    <ToggleGroupItem key={priority} value={String(priority)} className="size-7 min-w-7 border border-rule font-display data-[state=on]:border-frame data-[state=on]:bg-foreground data-[state=on]:text-background">
                      {priority}
                    </ToggleGroupItem>
                  ))}
                </ToggleGroup>
                <span className="text-[0.8125rem] text-ink-3">0 is most urgent</span>
              </span>
            </div>
          ) : (
            <span>
              {rule.sweep.label} <span className="text-ink-3">· priority {rule.sweep.priority}</span>
            </span>
          )}
          {editable ? (
            <span className="mt-2 flex flex-wrap items-center gap-2">
              <span className="label">Findings</span>
              <Choice
                label="How a sweep groups the rule's flags"
                value={rule.batch ?? "none"}
                changed={changed.has("batch")}
                options={[
                  { value: "none", label: "One per flag" },
                  { value: "by-file", label: "One per file" },
                  { value: "by-crate", label: "One per crate" },
                ]}
                onChange={(batch) => edit.save({ definition: { batch: batch === "none" ? null : (batch as RuleDefinition["batch"]) } }, "The batching is drafted.")}
              />
            </span>
          ) : null}
          {rule.mode === "change" ? (
            <span className="mt-1 block text-[0.875rem] text-ink-2">A sweep counts its flags and files no finding.</span>
          ) : rule.batch ? (
            <span className="mt-1 block text-[0.875rem] text-ink-2">One finding per {rule.batch === "by-file" ? "file" : "crate or package"}, listing its sites.</span>
          ) : null}
          {rule.sweep.unsure.length ? (
            <ul className="mt-1 grid gap-0.5 text-[0.875rem] text-ink-2">
              {rule.sweep.unsure.map((unsure, index) => (
                <li key={index}>
                  Unsure in <code>{unsure.paths?.join(", ") || unsure.matching}</code>: {unsure.reason}
                </li>
              ))}
            </ul>
          ) : null}
        </Field>
      ) : null}
      <Examples rule={rule} edit={edit} changed={changed} />
      {editable && principles.length ? (
        <Field label="Serves">
          <select
            aria-label="The principle this rule serves"
            value={rule.serves?.id ?? ""}
            onChange={(e) =>
              e.target.value !== (rule.serves?.id ?? "") &&
              edit.save(
                { definition: { source: e.target.value ? { kind: "principle", reference: e.target.value } : { kind: "owner" } } },
                e.target.value ? "The principle it serves is drafted." : "The rule serves no named principle now.",
              )
            }
            className={"h-8 max-w-full border border-rule bg-background px-2 text-[0.9375rem] text-foreground " + (changed.has("source") ? "redline" : "")}
          >
            <option value="">No principle</option>
            {principles.map((principle) => (
              <option key={principle.id} value={principle.id}>
                {principle.statement.length > 90 ? principle.statement.slice(0, 87) + "…" : principle.statement}
              </option>
            ))}
          </select>
          {rule.serves && showIds ? <code className="ml-2 text-[0.8125rem] text-ink-3">{rule.serves.id}</code> : null}
        </Field>
      ) : rule.serves && !tiered ? (
        <Field label="Serves">
          <span>
            {rule.serves.statement}
            {showIds ? <code className="ml-2 text-[0.8125rem] text-ink-3">{rule.serves.id}</code> : null}
          </span>
        </Field>
      ) : null}
      {tiered ? null : reference}
    </dl>
  );
  if (!tiered) return body;
  return (
    <div className="grid gap-4">
      {body}
      <details className="group border-t border-rule pt-3">
        <summary className="label flex cursor-pointer list-none items-center gap-1.5 text-ink-2 hover:text-foreground [&::-webkit-details-marker]:hidden">
          <ChevronDown aria-hidden="true" className="size-3 -rotate-90 transition-transform group-open:rotate-0" />
          Source, history and commands
        </summary>
        <dl className="mt-3 grid gap-3">{reference}</dl>
      </details>
    </div>
  );
}

/** A choice of a few values, each change a draft. */
function Choice({
  label,
  value,
  options,
  changed,
  onChange,
}: {
  label: string;
  value: string;
  options: { value: string; label: string }[];
  changed: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <ToggleGroup
      type="single"
      value={value}
      onValueChange={(next) => next && next !== value && onChange(next)}
      className={"flex-wrap justify-start gap-0 " + (changed ? "redline" : "")}
      aria-label={label}
    >
      {options.map((option) => (
        <ToggleGroupItem
          key={option.value}
          value={option.value}
          className="h-7 border border-rule px-2 font-serif text-[0.875rem] data-[state=on]:border-frame data-[state=on]:bg-foreground data-[state=on]:text-background"
        >
          {option.label}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}

/** The rule's examples, each with what it expects and what the enforcer
 * said (from `wh`'s proof), and, when editing, the way to add, change or
 * remove one. Saving runs them: a failing example is refused like a check
 * that cannot run. */
function Examples({ rule, edit, changed }: { rule: Rule; edit: ReturnType<typeof useRuleEdit>; changed: Set<string> }) {
  const { editable } = useDash();
  const [draft, setDraft] = useState<Example | null>(null);
  const runs = rule.proof?.examples ?? [];
  const save = (examples: Example[], success: string) => edit.save({ definition: { examples } }, success);
  if (!rule.examples.length && !editable) {
    return (
      <Field label="Examples">
        <span className="flex flex-wrap items-center gap-2">
          <Proof state={rule.proof?.state} />
          <span className="text-[0.875rem] text-ink-2 italic">{rule.proof?.summary ?? "No example proves this rule yet."}</span>
        </span>
      </Field>
    );
  }
  return (
    <Field label="Examples">
      <div className={"grid gap-2 " + (changed.has("examples") ? "redline" : "")}>
        <span className="flex flex-wrap items-center gap-2">
          <Proof state={rule.proof?.state} />
          <span className="text-[0.875rem] text-ink-2">{rule.proof?.summary}</span>
        </span>
        <ul className="grid gap-2">
          {rule.examples.map((example, index) => {
            const ran = runs.find((entry) => entry.index === index);
            return (
              <li key={index} className="grid gap-1">
                <span className="flex flex-wrap items-baseline gap-x-2 text-[0.875rem]">
                  <span className={"label " + (example.expected === "flag" ? "text-struck" : "")}>{example.expected === "flag" ? "Must flag" : "Must pass"}</span>
                  {ran ? (
                    <span className={"label " + (ran.holds ? "text-foreground" : "text-struck")}>
                      {ran.holds ? "held" : "did not hold"}: {ran.actual}
                      {ran.location ? ` at ${ran.location}` : ""}
                    </span>
                  ) : null}
                  {example.path ? <code>{example.path}</code> : null}
                  {example.fixture ? <code>{example.fixture}</code> : null}
                  <span>{example.reason}</span>
                  {editable ? (
                    <Button
                      variant="ghost"
                      size="sm"
                      className="h-6 text-ink-3"
                      onClick={() => save(rule.examples.filter((_, other) => other !== index), "The example is removed in the draft.")}
                    >
                      Remove
                    </Button>
                  ) : null}
                </span>
                {ran && !ran.holds ? <span className="text-[0.8125rem] text-ink-2 italic">{ran.detail}</span> : null}
                <pre className="overflow-x-auto border border-rule bg-card px-2 py-1.5 text-[0.75rem] whitespace-pre-wrap [overflow-wrap:anywhere]">{example.input}</pre>
              </li>
            );
          })}
        </ul>
        {editable && draft ? (
          <form
            className="grid gap-2 border border-frame p-3"
            onSubmit={async (event) => {
              event.preventDefault();
              const next: Example = { ...draft, path: draft.path?.trim() || null };
              if (await save([...rule.examples, next], "The example is drafted, and every example ran.")) setDraft(null);
            }}
          >
            <span className="label">{draft.expected === "flag" ? "An input the rule must flag" : "An input the rule must pass"}</span>
            <Textarea aria-label="Example input" value={draft.input} onChange={(event) => setDraft({ ...draft, input: event.target.value })} rows={3} className="font-mono text-[0.8125rem]" required />
            <input
              aria-label="The file it stands for"
              placeholder="the file it stands for, such as src/lib.rs"
              value={draft.path ?? ""}
              onChange={(event) => setDraft({ ...draft, path: event.target.value })}
              className="h-8 border border-input bg-background px-2 font-mono text-[0.8125rem]"
            />
            <input
              aria-label="Why"
              placeholder="why"
              value={draft.reason}
              onChange={(event) => setDraft({ ...draft, reason: event.target.value })}
              className="h-8 border border-input bg-background px-2 text-[0.9375rem]"
              required
            />
            <span className="flex gap-2">
              <Button type="submit" size="sm" disabled={!draft.input.trim() || !draft.reason.trim()}>
                Save draft
              </Button>
              <Button type="button" variant="ghost" size="sm" onClick={() => setDraft(null)}>
                Cancel
              </Button>
            </span>
          </form>
        ) : editable ? (
          <span className="flex flex-wrap gap-2">
            <Button variant="outline" size="sm" onClick={() => setDraft({ input: "", expected: "flag", reason: "", path: rule.paths.length ? null : "" })}>
              Add a flag example
            </Button>
            <Button variant="outline" size="sm" onClick={() => setDraft({ input: "", expected: "pass", reason: "", path: null })}>
              Add a pass example
            </Button>
          </span>
        ) : null}
      </div>
    </Field>
  );
}

/** Which fields of a rule differ from the last commit. */
export function useChanged(rule: Rule): Set<string> {
  const { data } = useDash();
  const pendingChange = data?.current?.pending?.changes.find((change) => change.id === rule.id);
  return new Set(rule.lifecycle === "new" ? ["statement"] : (pendingChange?.fields.map((field) => field.field) ?? []));
}

/** An opened rule: its fields, a refused edit, and the strength and retire
 * actions. Shared by every layout of the rules. */
export function RuleBody({
  rule,
  edit,
  changed,
  retiring,
  setRetiring,
  tiered = false,
}: {
  rule: Rule;
  edit: ReturnType<typeof useRuleEdit>;
  changed: Set<string>;
  retiring: boolean;
  setRetiring: (value: boolean) => void;
  /** Keep the reference fields (source, history, ids, commands) under one fold. */
  tiered?: boolean;
}) {
  const { editable } = useDash();
  return (
    <>
            {editable && !tiered ? (
              <p className="label mb-3 normal-case tracking-normal font-serif text-[0.8125rem] text-ink-3">
                Click any value to change it. Enter saves a draft, Esc puts it back.
              </p>
            ) : null}
            <Detail rule={rule} edit={edit} changed={changed} tiered={tiered} />
            {edit.refusal ? (
              <div role="alert" className="mt-4 border border-struck bg-wash p-3 text-[0.9375rem]">
                <p className="font-medium">Whetstone ran this check or its examples, and nothing was written:</p>
                <ul className="mt-1 list-disc pl-5 text-ink-2">
                  {edit.refusal.lines.map((text) => (
                    <li key={text}>{text}</li>
                  ))}
                </ul>
                <div className="mt-2 flex gap-2">
                  <Button size="sm" variant="outline" onClick={() => edit.refusal?.retry()}>
                    Save it anyway, unvalidated
                  </Button>
                  <Button size="sm" variant="ghost" onClick={edit.dismiss}>
                    Dismiss
                  </Button>
                </div>
              </div>
            ) : null}
            {editable ? (
              retiring ? (
                <div className="mt-4">
                  <Retire rule={rule} onDone={() => setRetiring(false)} />
                </div>
              ) : (
                <div className="mt-4 flex flex-wrap gap-2 border-t border-rule pt-3">
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() =>
                      edit.save(
                        { definition: { strength: rule.strength === "must" ? "should" : "must" } },
                        rule.strength === "must" ? "Drafted: it is now a soft rule." : "Drafted: it is now a hard rule.",
                      )
                    }
                  >
                    {rule.strength === "must" ? "Make it a soft rule" : "Make it a hard rule"}
                  </Button>
                  <Button size="sm" variant="ghost" className="text-struck" onClick={() => setRetiring(true)}>
                    Retire
                  </Button>
                </div>
              )
            ) : null}
    </>
  );
}
