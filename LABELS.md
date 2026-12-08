# Repository labels

The suggested label set is recorded in [`.github/labels.yml`](.github/labels.yml).
That file is a reference/configuration list; GitHub does not apply it automatically.

Create or update labels from the repository root with GitHub CLI (`gh`) authenticated
to this repository. For example:

```sh
gh label create "good first issue" --color 7057ff --description "A focused task suitable for a first contribution" --force
gh label create "help wanted" --color 008672 --description "Maintainer welcomes community help" --force
gh label create "documentation" --color 0075ca --description "Documentation or examples" --force
gh label create "testing" --color 1d76db --description "Tests, regression cases, or validation" --force
gh label create "needs-triage" --color ededed --description "Needs maintainer review and categorization" --force
gh label create "needs discussion" --color fbca04 --description "Needs agreement on scope or approach before implementation" --force
gh label create "blocked" --color b60205 --description "Cannot proceed until a dependency or decision is resolved" --force
```

The issue forms also refer to `bug`, `enhancement`, and `question`. Keep those labels
if they already exist; create them if they do not.

## Suggested usage

- `good first issue`: small, bounded tasks with clear acceptance criteria and no hidden prerequisite.
- `help wanted`: work that has a clear direction and is ready for outside help.
- `needs discussion`: proposals that need agreement before implementation.
- `needs-triage`: new reports awaiting maintainer review.
- `blocked`: work waiting on a decision, dependency, or upstream change.
- `documentation` / `testing`: cross-cutting contribution types; combine with the relevant topic label.
