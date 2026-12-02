import { useState } from "react";
import { Button } from "@/components/ui/button";
import { useDash } from "@/state";
import { Command } from "./marks";

/** A principle in the owner's own words, drafted through `wh change`. */
export function OwnPrinciple({ done }: { done: () => void }) {
  const { run, data } = useDash();
  const [id, setId] = useState("principle.");
  const [statement, setStatement] = useState("");
  const [why, setWhy] = useState("");
  const ready = id.trim().length > "principle.".length && statement.trim();
  const command = data?.current?.commands.principle;
  return (
    <div className="mt-3 grid max-w-[44rem] gap-2 border border-frame p-3">
      <label className="label" htmlFor="own-principle-id">Id</label>
      <input id="own-principle-id" value={id} onChange={(event) => setId(event.target.value)} className="h-8 border border-input bg-background px-2 font-mono text-[0.8125rem]" />
      <label className="label" htmlFor="own-principle">Principle</label>
      <input id="own-principle" value={statement} onChange={(event) => setStatement(event.target.value)} className="h-8 border border-input bg-background px-2 text-[0.9375rem]" />
      <label className="label" htmlFor="own-principle-why">Why (optional)</label>
      <input id="own-principle-why" value={why} onChange={(event) => setWhy(event.target.value)} className="h-8 border border-input bg-background px-2 text-[0.9375rem]" />
      {command ? <Command text={command} /> : null}
      <span className="flex gap-2">
        <Button
          size="sm"
          disabled={!ready}
          onClick={async () => {
            const outcome = await run(
              { kind: "principle", record_id: id.trim(), content: statement.trim(), rationale: why.trim() || null },
              "The principle is drafted.",
            );
            if (outcome.ok) done();
          }}
        >
          Save draft
        </Button>
        <Button variant="ghost" size="sm" onClick={done}>Cancel</Button>
      </span>
    </div>
  );
}

/** Strict mode (`require_served`): accepting refuses a rulebook in which a
 * principle has no rule or a rule serves none. */
export function Strict() {
  const { data, editable, run } = useDash();
  const strict = data?.current?.principle_coverage.require_served ?? false;
  const command = data?.current?.commands.strict;
  if (!editable) {
    return strict ? <p className="label">Every principle served (strict)</p> : null;
  }
  return (
    <div className="grid justify-items-start gap-1">
      <label className="flex cursor-pointer items-center gap-2 text-[0.875rem]">
        <input
          type="checkbox"
          checked={strict}
          onChange={() => run({ require_served: !strict }, strict ? "Strict mode is drafted off." : "Strict mode is drafted on: accepting refuses a gap.")}
          className="size-4 accent-[var(--primary)]"
        />
        Accept only when every principle is served (strict)
      </label>
      {command ? <Command text={command} /> : null}
    </div>
  );
}
