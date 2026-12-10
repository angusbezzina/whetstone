# Guidance ablation: does the remaining prose earn its context?

After onboarding converts what a machine can check, some guidance remains:
judgment, routing tables, runbooks. This recipe tests whether it changes
what an agent does, by running the same held-out task under conditions that
differ only in guidance text and grading the results blind.

**Cost, stated before anyone agrees:** four conditions by three replicates
is twelve agent runs per task, plus one judge pass per run. It is optional
and recommended once the rulebook is committed. The host runs it; wh never
runs an agent or a model, and never reads or stores the result. Record the
result in `whetstone.guidance-ablation.v1`
(`references/guidance-ablation-v1.schema.json` in the Whetstone
repository).

## 1. Pick held-out tasks

Choose one or two real tasks from the repository that a correction settled
after the rulebook was written, so no rule already answers them. Each needs:

- a starting commit before the correction;
- the task as a statement an agent can act on;
- an objective rubric: three to six yes/no criteria, one point each;
- probe tests: commands that pass when the task is done right.

## 2. Write the prune rule first

Write the rule that decides what is pruned, and commit it **before the first
run**, for example: "Drop the larger text set unless its median score beats
the smaller one's by two points." Record its commit; a rule written after
seeing scores is not a test.

## 3. Build four conditions

Each condition is a clean commit from the task's starting commit that
differs from the others **only in guidance text**:

| Condition | Guidance |
| --- | --- |
| `full` | Everything that remains after onboarding |
| `domain-only` | Only the domain runbooks for the task's area |
| `minimal` | Minimal root instructions (how to build and test, nothing else) |
| `minimal-plus-brief` | Minimal, plus `wh explain --for <the task's paths> --format markdown` |

Name the text sets (`root`, `domain`, `brief`) and which condition carries
each.

## 4. Run three fresh replicates per condition

Each run is a fresh, isolated agent session (a new worktree or clone, no
shared memory, the same model and settings) given only the task statement.
Keep each transcript and the final diff.

## 5. Audit what was opened

From each transcript, list the guidance files the agent **opened** (read on
purpose), as against those merely **loaded** into its context at start.
A file no run opened, in any condition, is a pruning candidate whatever the
scores say.

## 6. Grade blind

Strip branch names, commit ids, condition names and notes from each diff and
built artifact. A **separate judge model** (not the model under test) scores
each against the task's rubric, reasoning before each point. Run the probe
tests on each result. Record the judge model.

## 7. Record, prune, and close the loop

Fill `whetstone.guidance-ablation.v1`: the tasks, the prune rule and its
commit, the text sets, the conditions and their commits, each replicate's
opened files, probe results and judge score, and per text set the outcome
(`kept` or `pruned`) with the reason under the rule and the medians it
compared.

Then:

- delete the text sets the rule prunes, in a change the person reviews;
- turn any failure that recurs across replicates into a rule:
  `wh change --from-diff <the correction's commit> --json` and the draft it
  returns;
- report the scorecard, the files no agent opened, where extra text helped
  or hurt, and how `minimal-plus-brief` compared with `full`.
