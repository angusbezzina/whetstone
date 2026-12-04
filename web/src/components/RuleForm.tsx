import { useId, useState } from "react";
import { slug, type Enforcer, type Example, type FixtureReport, type RuleDefinition } from "@/api";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";
import { Textarea } from "@/components/ui/textarea";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { useDash } from "@/state";
import { Command, Proof } from "./marks";

/** One flag and one pass slot at least, so a rule is written with its
 * proof. */
function slots(examples: Example[]): Example[] {
  const out = [...examples];
  if (!out.some((example) => example.expected === "flag")) out.push({ input: "", expected: "flag", reason: "", path: "" });
  if (!out.some((example) => example.expected === "pass")) out.push({ input: "", expected: "pass", reason: "", path: "" });
  return out;
}

export type RuleDraft = {
  id: string | null;
  statement: string;
  rationale: string;
  definition: RuleDefinition;
};

const CHECKS: { kind: Enforcer["kind"]; label: string }[] = [
  { kind: "lint", label: "Lint" },
  { kind: "formatter", label: "Formatter" },
  { kind: "test", label: "Test" },
  { kind: "validator", label: "Script" },
  { kind: "ast", label: "Code pattern" },
];

const SWEEPS = [
  { value: "discuss", label: "Discuss before fixing", hint: "An agent only posts and asks." },
  { value: "confirm_first", label: "Fix once a person approves", hint: "A person approves the exact plan first." },
  { value: "draft_pr", label: "Fix as a draft PR", hint: "A mechanical fix an agent may open as a draft PR." },
  { value: "merge", label: "Merge the fix", hint: "The host may merge a fix with no person when its own guards pass. Only a proven rule takes it." },
] as const;

export const BLANK: RuleDefinition = {
  type: "rule",
  strength: "should",
  enforcer: { kind: "lint", tool: "", code: "" },
  examples: [],
  source: { kind: "owner" },
  paths: [],
  sweep: null,
  sweep_priority: null,
  sweep_unsure: [],
};

const KINDS: Enforcer["kind"][] = ["ast", "lint", "formatter", "test", "validator"];

/** A blank rule that serves a principle, checked by the enforcer its pack
 * hints at when the hint names one. */
export function blankServing(serves: string, hint: string | null): RuleDefinition {
  const kind = KINDS.find((candidate) => candidate === hint);
  return {
    ...BLANK,
    enforcer: kind ? enforcerFor(kind, BLANK.enforcer) : BLANK.enforcer,
    source: { kind: "principle", reference: serves },
  };
}

function enforcerFor(kind: Enforcer["kind"], from: Enforcer): Enforcer {
  if (kind === from.kind) return from;
  const text = "command" in from ? from.command : "tool" in from ? from.tool : "";
  switch (kind) {
    case "lint":
      return { kind, tool: text, code: "" };
    case "formatter":
      return { kind, tool: text };
    case "test":
    case "validator":
      return { kind, command: text };
    case "ast":
      return { kind, query: "", language: "rust" };
    case "rubric":
      return { kind, scope: "", criteria: [] };
  }
}

function Row({ label, htmlFor, children, hint }: { label: string; htmlFor?: string; children: React.ReactNode; hint?: string }) {
  return (
    <div className="grid gap-1.5 sm:grid-cols-[8.5rem_1fr] sm:gap-4">
      <label htmlFor={htmlFor} className="label pt-2">
        {label}
      </label>
      <div className="grid min-w-0 gap-1.5">
        {children}
        {hint ? <p className="text-[0.8125rem] text-ink-3">{hint}</p> : null}
      </div>
    </div>
  );
}

/** The rule as a form: every field `wh change` takes, in plain words. Saving
 * writes a draft; nothing is committed until the pending bar accepts it. */
export function RuleForm({
  initial,
  submitLabel,
  onDone,
  onCancel,
  withStrength = true,
}: {
  initial: RuleDraft;
  submitLabel: string;
  onDone: () => void;
  onCancel: () => void;
  withStrength?: boolean;
}) {
  const { run, data } = useDash();
  const uid = useId();
  const principles = data?.current?.principles ?? [];
  const [statement, setStatement] = useState(initial.statement);
  const [rationale, setRationale] = useState(initial.rationale);
  const [definition, setDefinition] = useState<RuleDefinition>(initial.definition);
  const [paths, setPaths] = useState(initial.definition.paths.join("\n"));
  const [exclude, setExclude] = useState(
    initial.definition.exclude == null ? "" : initial.definition.exclude.length ? initial.definition.exclude.join("\n") : "none",
  );
  const [examples, setExamples] = useState<Example[]>(slots(initial.definition.examples ?? []));
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<string[] | null>(null);
  const [preview, setPreview] = useState<{ fixtures: FixtureReport[]; command: string | null; summary: string } | null>(null);
  const setExample = (index: number, next: Partial<Example>) =>
    setExamples(examples.map((example, other) => (other === index ? { ...example, ...next } : example)));
  const enforcer = definition.enforcer;
  const setEnforcer = (next: Partial<Record<string, string>>) =>
    setDefinition({ ...definition, enforcer: { ...enforcer, ...next } as Enforcer });
  // The principle the rule serves is its source. Clearing it falls back to
  // the source the rule had before, or to the owner for a new rule.
  const sourceOf = (value: unknown) => (value && typeof value === "object" ? (value as { kind?: string; reference?: string | null }) : null);
  const serves = sourceOf(definition.source)?.kind === "principle" ? (sourceOf(definition.source)?.reference ?? "") : "";
  const setServes = (id: string) => {
    const before = sourceOf(initial.definition.source);
    const fallback = before && before.kind !== "principle" ? initial.definition.source : { kind: "owner" };
    setDefinition({ ...definition, source: id ? { kind: "principle", reference: id } : fallback });
  };

  const globs = (text: string) =>
    text
      .split(/[\n,]/)
      .map((path) => path.trim())
      .filter(Boolean);
  const request = (allowUnvalidated: boolean, dryRun: boolean) => ({
    kind: "rule" as const,
    record_id: initial.id ?? `rule.${slug(statement)}`,
    content: statement.trim(),
    rationale: rationale.trim() || null,
    definition: {
      ...definition,
      paths: globs(paths),
      exclude: exclude.trim() === "" ? null : exclude.trim() === "none" ? [] : globs(exclude),
      examples: examples
        .filter((example) => example.input.trim())
        .map((example) => ({
          ...example,
          path: example.path?.trim() || null,
          reason: example.reason.trim() || (example.expected === "flag" ? "The rule must flag it." : "The rule must pass it."),
        })),
    } satisfies RuleDefinition,
    allow_unvalidated: allowUnvalidated || undefined,
    preview: dryRun || undefined,
  });
  const save = async (allowUnvalidated: boolean) => {
    setBusy(true);
    const outcome = await run(
      request(allowUnvalidated, false),
      initial.id ? "Saved as a draft. Review it in the pending changes." : "Added as a draft. Review it in the pending changes.",
    );
    setBusy(false);
    if (outcome.ok) onDone();
    else if (outcome.needsInput)
      setRefusal(outcome.response?.blocking_questions.length ? outcome.response.blocking_questions : [outcome.error ?? "The change was refused."]);
  };
  /** Run the probe and the examples, write nothing, and show what the
   * terminal would type to write it. */
  const check = async () => {
    setBusy(true);
    const outcome = await run(request(false, true));
    setBusy(false);
    const data = (outcome.response?.data ?? {}) as { fixtures?: FixtureReport[]; write_command?: string; command?: string };
    setPreview({
      fixtures: data.fixtures ?? [],
      command: data.write_command ?? data.command ?? null,
      summary: outcome.response?.blocking_questions[0] ?? outcome.response?.summary ?? "",
    });
  };

  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        save(false);
      }}
    >
      <Row label="Rule" htmlFor={uid + "s"}>
        <Textarea id={uid + "s"} value={statement} onChange={(e) => setStatement(e.target.value)} rows={2} required className="text-[1.0625rem]" />
      </Row>
      <Row label="Why" htmlFor={uid + "r"} hint="Agents and reviewers see this next to every violation.">
        <Textarea id={uid + "r"} value={rationale} onChange={(e) => setRationale(e.target.value)} rows={2} required />
      </Row>
      {withStrength ? (
        <Row label="Strength">
          <RadioGroup
            value={definition.strength}
            onValueChange={(value) => setDefinition({ ...definition, strength: value as "must" | "should" })}
            className="grid gap-2 sm:grid-cols-2"
          >
            {(
              [
                ["must", "Hard rule", "Must hold. A violation fails the commit, the push or CI."],
                ["should", "Soft rule", "Should hold. A violation is reported and never blocks."],
              ] as const
            ).map(([value, label, hint]) => (
              <label key={value} className="flex cursor-pointer items-start gap-2 border border-rule p-2.5 has-[[data-state=checked]]:border-frame">
                <RadioGroupItem value={value} className="mt-1" />
                <span>
                  <span className="display block text-[0.8125rem] font-medium">{label} ({value})</span>
                  <span className="text-[0.875rem] text-ink-2">{hint}</span>
                </span>
              </label>
            ))}
          </RadioGroup>
        </Row>
      ) : null}
      <Row label="Checked by">
        <ToggleGroup
          type="single"
          value={enforcer.kind}
          onValueChange={(kind) => kind && setDefinition({ ...definition, enforcer: enforcerFor(kind as Enforcer["kind"], enforcer) })}
          className="flex-wrap justify-start gap-0"
          aria-label="How the rule is checked"
        >
          {CHECKS.map((check) => (
            <ToggleGroupItem
              key={check.kind}
              value={check.kind}
              className="border border-rule font-display text-[0.75rem] tracking-[0.06em] uppercase data-[state=on]:border-frame data-[state=on]:bg-foreground data-[state=on]:text-background"
            >
              {check.label}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        {enforcer.kind === "lint" ? (
          <div className="grid gap-2 sm:grid-cols-[1fr_12rem]">
            <Input aria-label="Lint command" placeholder="cargo clippy --all-targets -- -D warnings" value={enforcer.tool} onChange={(e) => setEnforcer({ tool: e.target.value })} className="font-mono text-[0.8125rem]" required />
            <Input aria-label="Lint code" placeholder="dead_code" value={enforcer.code} onChange={(e) => setEnforcer({ code: e.target.value })} className="font-mono text-[0.8125rem]" required />
          </div>
        ) : enforcer.kind === "formatter" ? (
          <Input aria-label="Formatter check command" placeholder="cargo fmt --all --check" value={enforcer.tool} onChange={(e) => setEnforcer({ tool: e.target.value })} className="font-mono text-[0.8125rem]" required />
        ) : enforcer.kind === "ast" ? (
          <div className="grid gap-2">
            <Textarea aria-label="Tree-sitter query" placeholder="((macro_invocation macro: (identifier) @name) @match (#eq? @name &quot;dbg&quot;))" value={enforcer.query} onChange={(e) => setEnforcer({ query: e.target.value })} className="font-mono text-[0.8125rem]" rows={3} required />
            <Input aria-label="Language" placeholder="rust" value={enforcer.language ?? ""} onChange={(e) => setEnforcer({ language: e.target.value })} className="w-40 font-mono text-[0.8125rem]" />
          </div>
        ) : enforcer.kind === "rubric" ? (
          <p className="text-ink-3">A rubric a host judges ({enforcer.criteria.length} criteria over {enforcer.scope}); edit it with wh change.</p>
        ) : (
          <Input aria-label="Command" placeholder={enforcer.kind === "test" ? "cargo test" : "sh whetstone/checks/my-check.sh"} value={enforcer.command} onChange={(e) => setEnforcer({ command: e.target.value })} className="font-mono text-[0.8125rem]" required />
        )}
      </Row>
      <Row
        label="Serves"
        htmlFor={uid + "v"}
        hint={
          principles.length
            ? "The principle this rule exists for. Explain and every sweep finding name it."
            : "No principle is held yet. Adopt one under Principles and the rule can name it."
        }
      >
        <select
          id={uid + "v"}
          value={serves}
          onChange={(e) => setServes(e.target.value)}
          disabled={!principles.length}
          className="h-9 w-full min-w-0 border border-rule bg-background px-2 text-[0.9375rem] text-foreground disabled:text-ink-3"
        >
          <option value="">No principle</option>
          {principles.map((principle) => (
            <option key={principle.id} value={principle.id}>
              {principle.statement.length > 90 ? principle.statement.slice(0, 87) + "…" : principle.statement}
            </option>
          ))}
        </select>
      </Row>
      <Row label="Applies to" htmlFor={uid + "p"} hint="One glob per line. Leave empty for the whole repository.">
        <Textarea id={uid + "p"} value={paths} onChange={(e) => setPaths(e.target.value)} rows={2} placeholder="(empty: the whole repository)" className="font-mono text-[0.8125rem]" />
      </Row>
      <Row label="Except" htmlFor={uid + "x"} hint="One glob per line; empty leaves out generated code, none leaves out nothing.">
        <Textarea id={uid + "x"} value={exclude} onChange={(e) => setExclude(e.target.value)} rows={1} placeholder="(empty: generated code)" className="font-mono text-[0.8125rem]" />
      </Row>
      <Row label="Checks">
        <ToggleGroup
          type="single"
          value={definition.mode ?? "tree"}
          onValueChange={(mode) => mode && setDefinition({ ...definition, mode: mode as RuleDefinition["mode"] })}
          className="flex-wrap justify-start gap-0"
          aria-label="What the rule checks"
        >
          {(
            [
              ["tree", "Every file in scope"],
              ["change", "Only a change against a base"],
            ] as const
          ).map(([value, label]) => (
            <ToggleGroupItem key={value} value={value} className="border border-rule font-serif text-[0.875rem] data-[state=on]:border-frame data-[state=on]:bg-foreground data-[state=on]:text-background">
              {label}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </Row>
      <Row label="Examples" hint="An input the rule must flag and one it must pass; each runs against the check before the rule is written. The path picks the language and, outside the rule's paths, proves its scope.">
        {examples.map((example, index) => (
          <div key={index} className="grid gap-1.5 border-l border-rule pl-3">
            <span className={"label " + (example.expected === "flag" ? "text-struck" : "")}>{example.expected === "flag" ? "Must flag" : "Must pass"}</span>
            <Textarea
              aria-label={example.expected === "flag" ? "An input the rule must flag" : "An input the rule must pass"}
              value={example.input}
              onChange={(e) => setExample(index, { input: e.target.value })}
              rows={2}
              className="font-mono text-[0.8125rem]"
            />
            <div className="grid gap-2 sm:grid-cols-[14rem_1fr]">
              <Input aria-label="The file it stands for" placeholder="src/lib.rs" value={example.path ?? ""} onChange={(e) => setExample(index, { path: e.target.value })} className="font-mono text-[0.8125rem]" />
              <Input aria-label="Why" placeholder="why" value={example.reason} onChange={(e) => setExample(index, { reason: e.target.value })} />
            </div>
          </div>
        ))}
        <span className="flex flex-wrap gap-2">
          <Button type="button" variant="ghost" size="sm" className="-ml-3" onClick={() => setExamples([...examples, { input: "", expected: "flag", reason: "", path: "" }])}>
            Another flag example
          </Button>
          <Button type="button" variant="ghost" size="sm" onClick={() => setExamples([...examples, { input: "", expected: "pass", reason: "", path: "" }])}>
            Another pass example
          </Button>
        </span>
      </Row>
      {definition.strength === "should" ? (
        <Row label="Findings">
          <ToggleGroup
            type="single"
            value={definition.batch ?? "none"}
            onValueChange={(batch) => batch && setDefinition({ ...definition, batch: batch === "none" ? null : (batch as RuleDefinition["batch"]) })}
            className="flex-wrap justify-start gap-0"
            aria-label="How a sweep groups the rule's flags"
          >
            {(
              [
                ["none", "One per flag"],
                ["by-file", "One per file"],
                ["by-crate", "One per crate"],
              ] as const
            ).map(([value, label]) => (
              <ToggleGroupItem key={value} value={value} className="border border-rule font-serif text-[0.875rem] data-[state=on]:border-frame data-[state=on]:bg-foreground data-[state=on]:text-background">
                {label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </Row>
      ) : null}
      {definition.strength === "should" ? (
        <Row label="When broken">
          <RadioGroup
            value={definition.sweep ?? "discuss"}
            onValueChange={(value) => setDefinition({ ...definition, sweep: value === "discuss" ? null : (value as RuleDefinition["sweep"]) })}
            className="grid gap-1.5"
          >
            {SWEEPS.map((sweep) => (
              <label key={sweep.value} className="flex cursor-pointer items-baseline gap-2">
                <RadioGroupItem value={sweep.value} className="translate-y-0.5" />
                <span>
                  {sweep.label} <span className="text-[0.875rem] text-ink-3">{sweep.hint}</span>
                </span>
              </label>
            ))}
          </RadioGroup>
          <div className="flex items-center gap-3">
            <span className="label">Priority</span>
            <ToggleGroup
              type="single"
              value={String(definition.sweep_priority ?? 2)}
              onValueChange={(value) => value && setDefinition({ ...definition, sweep_priority: value === "2" ? null : Number(value) })}
              className="gap-0"
              aria-label="Sweep priority, 0 most urgent"
            >
              {[0, 1, 2, 3, 4].map((priority) => (
                <ToggleGroupItem key={priority} value={String(priority)} className="size-8 min-w-8 border border-rule font-display data-[state=on]:border-frame data-[state=on]:bg-foreground data-[state=on]:text-background">
                  {priority}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
            <span className="text-[0.8125rem] text-ink-3">0 is most urgent</span>
          </div>
        </Row>
      ) : null}
      {preview ? (
        <div role="status" className="grid gap-2 border border-frame p-3 text-[0.9375rem] sm:ml-[10.5rem]">
          {preview.fixtures.length ? (
            preview.fixtures.map((report) => (
              <div key={report.rule} className="grid gap-1">
                <span className="flex flex-wrap items-center gap-2">
                  <Proof state={report.state} />
                  <span className="text-ink-2">{report.summary}</span>
                </span>
                <ul className="grid gap-0.5 text-[0.875rem]">
                  {report.examples.map((ran) => (
                    <li key={ran.index}>
                      <span className={"label mr-2 " + (ran.holds ? "" : "text-struck")}>
                        {ran.expected === "flag" ? "Must flag" : "Must pass"} · {ran.holds ? "held" : "did not hold"}: {ran.actual}
                      </span>
                      {ran.location ? <code className="mr-2">{ran.location}</code> : null}
                      <span className="text-ink-2">{ran.holds ? ran.reason : ran.detail}</span>
                    </li>
                  ))}
                </ul>
              </div>
            ))
          ) : (
            <p className="text-ink-2">{preview.summary}</p>
          )}
          {preview.command ? (
            <span className="grid gap-1">
              <span className="label">The same from a terminal</span>
              <Command text={preview.command} />
            </span>
          ) : null}
        </div>
      ) : null}
      {refusal ? (
        <div role="alert" className="border border-struck bg-wash p-3 text-[0.9375rem]">
          <p className="font-medium">Whetstone ran this check or its examples, and nothing was written:</p>
          <ul className="mt-1 list-disc pl-5 text-ink-2">
            {refusal.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
          <Button type="button" variant="link" className="mt-1" disabled={busy} onClick={() => save(true)}>
            Save it anyway, unvalidated
          </Button>
        </div>
      ) : null}
      <div className="flex flex-wrap gap-2 sm:pl-[10.5rem]">
        <Button type="submit" disabled={busy || !statement.trim()}>
          {busy ? "Checking…" : submitLabel}
        </Button>
        <Button type="button" variant="outline" disabled={busy || !statement.trim()} onClick={check}>
          Run the examples
        </Button>
        <Button type="button" variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
