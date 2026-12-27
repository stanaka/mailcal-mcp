const test = require("node:test")
const assert = require("node:assert/strict")
const { readFileSync } = require("node:fs")

// Run the exact inline github-script without a checkout in the privileged job.
const workflow = name => readFileSync('.github/workflows/' + name + '.yml', 'utf8')
const AsyncFunction = (async () => {}).constructor
const run = new AsyncFunction("github", "context", "core", workflow("size").split("script: |\n")[1])
const file = (additions, deletions = 0, filename = "tests/test.rs") => ({ filename, additions, deletions })

async function event({ lines = 801, files = [file(lines)], target = false, action = "opened",
                       title = "feat(core)!: add checks", body, changed_files = files.length,
                       labels = ["bug", "size/XS", "size/L"] } = {}) {
  const failures = [], warnings = [], writes = []
  const pr = { number: 7, title, body, changed_files, head: { sha: "abc", repo: { fork: true } } }
  const context = { repo: { owner: "example", repo: "base" }, payload: { action, pull_request: pr },
                    eventName: target ? "pull_request_target" : "pull_request" }
  const pulls = { get: () => ({ data: pr }), listFiles: Symbol() }
  const issues = {
    listLabelsOnIssue: Symbol(),
    addLabels(params) {
      writes.push(...params.labels)
      labels.push(...params.labels)
      return { data: labels.map(name => ({ name })) }
    },
    removeLabel({ name }) {
      writes.push(name)
      labels.splice(labels.indexOf(name), 1)
    },
  }
  const github = {
    rest: { pulls, issues },
    paginate(method, params) {
      assert.equal(params.per_page, 100)
      if (method === pulls.listFiles) return files
      assert.equal(method, issues.listLabelsOnIssue)
      return labels.map(name => ({ name }))
    },
  }
  await run(github, context, { info() {}, setFailed: x => failures.push(x), warning: x => warnings.push(x) })
  if (!target) assert.deepEqual(writes, [])
  return { failures, warnings, labels, writes }
}

test("fork events and edits use separate permissions", () => {
  for (const name of ["ci", "labels"]) {
    assert.match(workflow(name), /types: \[opened, reopened, synchronize, edited\]/)
    assert.match(workflow(name), /uses: \.\/\.github\/workflows\/size.yml/)
  }
  assert.match(workflow("ci"), /pull_request:/)
  assert.doesNotMatch(workflow("ci"), /write/)
  assert.match(workflow("labels"), /pull_request_target:/)
  assert.match(workflow("labels"), /pull-requests: write/)
  assert.doesNotMatch(workflow("labels") + workflow("size"), /checkout|run:|\$\{\{(?! github.event.pull_request.number \}\})/)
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
