const test = require("node:test")
const assert = require("node:assert/strict")
const { readFileSync } = require("node:fs")

// Run the exact inline github-script without a checkout in the privileged job.
const workflow = name => readFileSync('.github/workflows/' + name + '.yml', 'utf8')
const AsyncFunction = (async () => {}).constructor
// Match the reviewed YAML literally. Keep the script as a single block scalar
// so an extra job or action cannot hide below the script delimiter.
const reviewed = {
  ci: `name: CI
on:
  pull_request:
    types: [opened, reopened, synchronize, edited]

permissions: {}

jobs:
  check:
    runs-on: ubuntu-latest
    timeout-minutes: 15
    permissions:
      contents: read
    steps:
      - uses: actions/checkout@d23441a48e516b6c34aea4fa41551a30e30af803 # v6
        with:
          persist-credentials: false
      - run: make check

  metadata:
    permissions:
      pull-requests: read
    uses: ./.github/workflows/size.yml`,
  labels: `name: Label pull request
on:
  pull_request_target:
    types: [opened, reopened, synchronize, edited]

# Load the reusable workflow from the same trusted base revision.
permissions:
  pull-requests: write

concurrency: size-label-\${{ github.event.pull_request.number }}

jobs:
  label:
    uses: ./.github/workflows/size.yml`,
  size: `name: Pull request policy
on: workflow_call

jobs:
  policy:
    runs-on: ubuntu-latest
    timeout-minutes: 5
    steps:
      - uses: actions/github-script@ed597411d8f924073f98dfc5c65a23a2325f34cd # v8
        with:
          script: |`,
}

function checkWorkflow(name, source) {
  const yaml = source.replace(/\r\n/g, "\n").trimEnd()
  if (name !== "size") return assert.equal(yaml, reviewed[name], name + " workflow changed")
  const [header, script, ...extra] = yaml.split("script: |\n")
  assert.equal(header + "script: |", reviewed.size)
  assert.equal(extra.length, 0)
  assert.ok(script)
  assert.doesNotMatch(script, /^(?! {12}|$)|\$\{\{/m)
  return script
}

const run = new AsyncFunction("github", "context", "core", checkWorkflow("size", workflow("size")))
const file = (additions, deletions = 0, filename = "tests/test.rs") => ({ filename, additions, deletions })

async function event({ lines = 801, files = [file(lines)], target = false, action = "opened",
                       title = "feat(core)!: add checks", body, changed_files = files.length,
                       labels = ["bug", "size/XS", "size/L"] } = {}) {
  const failures = [], warnings = [], writes = [], info = []
  const pr = { number: 7, title, body, changed_files, head: { sha: "abc", repo: { fork: true, full_name: "outsider/fork" } } }
  const context = { repo: { owner: "example", repo: "base" }, payload: { action, pull_request: pr },
                    eventName: target ? "pull_request_target" : "pull_request" }
  const pull = { ...context.repo, pull_number: 7 }
  const issue = { ...context.repo, issue_number: 7 }
  const pulls = {
    get(params) {
      assert.deepEqual(params, pull)
      return { data: pr }
    },
    listFiles: Symbol(),
  }
  const issues = {
    listLabelsOnIssue: Symbol(),
    addLabels(params) {
      assert.deepEqual(params, { ...issue, labels: params.labels })
      writes.push(params)
      labels.push(...params.labels)
      return { data: labels.map(name => ({ name })) }
    },
    removeLabel(params) {
      const { name } = params
      assert.deepEqual(params, { ...issue, name })
      writes.push(params)
      labels.splice(labels.indexOf(name), 1)
    },
  }
  const github = {
    rest: { pulls, issues },
    paginate(method, params) {
      assert.deepEqual(params, { ...(method === pulls.listFiles ? pull : issue), per_page: 100 })
      if (method === pulls.listFiles) return files
      assert.equal(method, issues.listLabelsOnIssue)
      return labels.map(name => ({ name }))
    },
  }
  await run(github, context, { info: x => info.push(x), setFailed: x => failures.push(x), warning: x => warnings.push(x) })
  if (!target) assert.deepEqual(writes, [])
  return { failures, warnings, labels, writes, info }
}

test("PR checks and the base labeler use only reviewed triggers, permissions and steps", () => {
  for (const name of Object.keys(reviewed)) checkWorkflow(name, workflow(name))
})

test("reject unsafe workflow variants without executing them", () => {
  for (const [name, before, after] of [
    ["ci", "pull_request:", "pull_request_target:"],
    ["ci", "contents: read", "packages: write"],
    ["ci", "persist-credentials: false", "persist-credentials: true"],
    ["ci", "permissions: {}", "env: { TOKEN: ${{ secrets.PUBLISH }} }"],
    ["labels", "pull-requests: write", "pull-requests: write\n  contents: write"],
    ["labels", "label:", "label:\n    secrets: inherit"],
    ["size", "const repo = context.repo", "const repo = '${{ github.event.pull_request.title }}'"],
    ["size", /$/, "\n      - uses: actions/checkout@v6"],
  ]) {
    const variant = workflow(name).replace(before, after)
    assert.notEqual(variant, workflow(name))
    assert.throws(() => checkWorkflow(name, variant), assert.AssertionError)
  }
})

test("fork metadata stays out of diagnostics and only the base PR gets size writes", async () => {
  const marker = 'canary ${{ secrets.PUBLISH }} $(echo inert) " `example`\n::warning::canary'
  const input = {
    action: "edited", title: "fix: " + marker, body: "## Size justification\n" + marker,
    files: [file(801, 0, marker)], labels: [marker, "size/S"],
  }
  for (const target of [false, true]) {
    const result = await event({ ...input, target })
    const issue = { owner: "example", repo: "base", issue_number: 7 }
    assert.deepEqual(result.writes, target ? [
      { ...issue, labels: ["size/XL"] }, { ...issue, name: "size/S" },
    ] : [])
    assert.deepEqual(result.labels, [marker, target ? "size/XL" : "size/S"])
    assert.deepEqual(result.failures, [])
    assert.deepEqual(result.info, ["801 counted lines (size/XL)"])
    assert.deepEqual(result.warnings, ["Explain the size of this PR in the description."])
  }
})

test("full diff boundaries, warnings and stale label removal", async () => {
  for (const [lines, size] of [[0,"XS"], [50,"XS"], [51,"S"], [200,"S"], [201,"M"],
                               [400,"M"], [401,"L"], [800,"L"], [801,"XL"]]) {
    const files = [file(0, Math.floor(lines / 2)), file(Math.ceil(lines / 2))]
    const { labels, warnings } = await event({ files, target: true })
    assert.deepEqual(labels, ["bug", "size/" + size])
    assert.equal(warnings.length, Number(lines > 400))
    assert.equal((await event({ files })).failures.length, Number(lines > 800))
  }
})

test("excluded-only changes and incomplete listings", async () => {
  const files = ["Cargo.lock", "web/package-lock.json", "vendor/lib.rs", "src/generated/x",
                 "a.generated.rs", "tests/fixtures/large/file"].map(name => file(900, 0, name))
  const result = await event({ target: true, files, labels: ["size/XS"] })
  assert.deepEqual(result.writes, [])
  await assert.rejects(event({ files, changed_files: 7, target: true }), /Incomplete/)
})

test("titles require a type and summary", async () => {
  for (const title of ["", "Update stuff", "feat: ", "feat(): bad", "fix:no space"]) {
    assert.equal((await event({ lines: 1, title })).failures.length, 1)
  }
  assert.deepEqual((await event({ lines: 1, title: "fix: handle inputs" })).failures, [])
})

test("editing an XL description clears the failure on the same SHA", async () => {
  for (const body of [null, "", "## Size justification\n \n## Tests\nok",
                      "## Size justification\n<!-- placeholder -->", "# Size justification\ntext"]) {
    assert.equal((await event({ body })).failures.length, 1)
  }
  const body = "## Size justification\r\n\r\nReview these together.\r\n## Tests"
  assert.deepEqual((await event({ action: "edited", body })).failures, [])
})
