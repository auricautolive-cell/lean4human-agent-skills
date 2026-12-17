# Check public research evidence

**Attribution during proof review.** Match each credited claim to the author and locator of the passage that states it. Keep the question, answers, comments and later refinements separate. If an extracted author or locator is blank, inspect the original record keys and retry the selection, especially in offline snapshots. Resolve conflicts against the primary passage. If unavailable, attribute the report to its immediate source and leave original credit unverified.

**Before the first GitHub GET**, attach the relevant filter to the retrieval command, including for anonymous curl. Print a compact issue index. For long discussions use the comments filter below, with the supplied comment IDs. Never print raw JSON or pipe it to cat.

**Missing target definition.** If permitted reads cannot recover a rule needed to check a witness, give a partial answer. Name the missing rule and the step it controls. Prove the independent parts only. Do not choose a rule from memory or present a construction under a guessed definition, even conditionally.

**Reporting an accepted proof.** Open with exactly what the frozen proposition guarantees. For a stronger helper, read its full declaration and state its hypotheses and conclusion separately. For an existential result, include a sentence naming any extra properties of the constructed witnesses that the declaration does not guarantee. Check each against the proof body or attribute it to the contributor. Keep those details out of the opening verdict.

## Compare revisions

For focused triage, add this selection to the detail filter alongside the required counts, unresolved locators, edition and eligibility fields. Index all points and expand only disputed ones. Pass a distinctive phrase from the previous claim or a renamed locator with `jq --arg re '...'`. Use `--arg re '^$'` for the first round.

```jq
[.findingResults[]? | .locator // empty] as $loc |
{index: [.points[] | [.locator, .disposition.kind]],
 findings: .findingResults,
 rows: [.points[] | .locator as $key |
   select(($loc | index($key)) != null or
          ([.locator, .statement] | join(" ") | test($re; "i"))) |
   {locator, statement, quote, kind: .disposition.kind,
    lean: .disposition.publication.leanStatement}]}
```

Check renamed or split points by claim. Carry forward relevant terms even if the successor has no findings. Check the evidence and any resolution before reporting a correction. Flag unmatched findings or clipped text. A complete revision still needs every point.

## Papers and proof status

**Screening an arXiv listing.** Use an HTML parser to capture distinct IDs in sample order. Check the count before fetching abstracts. If no IDs were recovered, retry parsing the same response or report the gap. Never substitute a different sample. If `recent` lacks abstracts and a read remains, try the same category's `new` page. Use only the abstract link inside each `dt` to identify its following `dd`, since abstracts can cite other papers. Match by ID before printing. Show only sampled records in order, with short excerpts and missing IDs. Distinguish complete abstracts, excerpts and unchecked papers. Keep recommendations provisional until the relevant source passages are verified.

**Reviewing a shortcut to a paper's proof.** Search the paper for the construction itself. Read the lemmas that build it, even if the cited result only refers to an intermediate theorem. Cite the original construction and its hypotheses. If a hypothesis fails in the shortcut, identify it and verify the replacement argument. Flag any step whose source you could not check.

**Before using a paper's result or reporting a counterexample**, check its definitions and hypotheses. PDF text can silently lose bars, accents and adjacency marks. Plan the notation check below before the first GET. Keep encoded images out of shell output, including when passing data to an image viewer. Verify decisive symbols against the same edition's page, source or explicit equivalent wording before stating a lemma. If unresolved, state the assumed reading up front, show how the alternative changes the argument and keep the conclusion conditional. Check counterexamples under the paper's definitions. Leave the theorem unchallenged while the reading is uncertain. Test transfer to the frozen target separately.

**Checking proof status across paper rounds.** Filter each round's first detail GET in the same command, before terminal output. Keep the full locator index even for a narrow question. Round JSON can contain long embedded drafts. For example, replace `TOPIC` with the requested terms and pipe the response through:

```sh
jq -c --arg re 'TOPIC' '
  [.points[]? | select([.locator,.quote,.statement] | join(" ") | test($re;"i"))
    | {locator,quote,statement}] as $hits |
  {id,title,status,sourceUrl,sourceSha256,pointCount,approvalThreshold,
   review: (.history.review | {supports,objections}),
   milestones: [.history.milestones[]? | [.status,.at]],
   counts: ([.points[]?.disposition.kind] | group_by(.) | map([.[0],length])),
   plan: [.planResults[]? | [.locator,.kind,.target,.problemId,.publicationStage]],
   passages: $hits,
   excerpts: (if ($hits|length)==0 then [.points[]? | [.locator,.statement[:120]]] else [] end)}'
```

Read review totals and milestones from their named fields on the first request. The fields of `history` have different types. Count approvals for this round only. Flag missing values.

Use excerpts to locate missing evidence and flag any unchecked wording. Follow each requested `derived` chain within its round. Use one detail GET per distinct current problem ID. On the first read include `status`, `acceptedSolution` and both `proofs` and `disproofs` alongside any requested statement. Keep `pullRequestNumber`, `proofSha`, `commitUrl` and `runUrl` for each entry. Match the accepted PR number in `proofs` for `proved` or `disproofs` for `disproved`. Distinguish the tested commit from the merge and flag missing or ambiguous matches. For a public proof-status comparison, prioritize these reads over comments and revision eligibility unless requested. Report missing links or cycles. A completed inventory or ready publication alone cannot establish a Lean proof.

**Checking a submitted proof.** Even during a paper comparison, reserve two reads for a relevant PR. Get its current `head.sha` from `repos/OWNER/REPO/pulls/NUMBER`, then inspect `repos/OWNER/REPO/commits/SHA/check-runs?per_page=100`. Compare the returned count with `total_count` and flag unread pages. Report proof checks separately from publication checks and site acceptance. Recent workflow runs can omit a failed proof check.

**Locating the failed step.** When both `Mathesis paper proof` and `Paper contribution checks` fail, inspect the failed `Paper contribution checks` job first at `repos/OWNER/REPO/actions/jobs/ID`. The former can be a summary with no steps. Ignore skipped namesakes. Match the head SHA, run and attempt. If steps are empty, look for the executing job on that head. Use its logs or receipts to identify the first diagnostic before recommending a fix. A failed check alone leaves the mathematical claim undecided.

**Reading an accepted proof or pending PR.** Use `acceptedSolution.mergeSha` from the problem detail for an accepted result or the head SHA for a pending PR. Even for a single anonymous GET, pipe the first commit response directly into the filter below. Raw JSON can include every proof module. Print the file index and entry patch first. For `pulls/NUMBER/files` use `.[]` instead of `.files[]`.

```sh
gh api 'repos/OWNER/REPO/commits/SHA' | jq -r --arg entry 'lean/proofs/proposition/Solution.lean' '
  .files[] | (.patch // "") as $p |
  ([.filename,.status,.additions,($p | split("\n") | map(select(startswith("+"))) | length)] | @tsv),
  (select(.filename == $entry) | $p)'
```

Set `entry` to the target's path. For anonymous reads replace the command before the pipe with `curl -qfsS 'https://api.github.com/repos/OWNER/REPO/commits/SHA'`. Preserve failures with `set -o pipefail`. For a saved response or a tight read budget, reuse the same bytes and select each needed patch by exact indexed path. Keep patch bodies out of the index. Only a complete added-file patch shows the whole file. For missing or partial patches, reserve reads for the defining files at the checked SHA. Import names alone do not determine repository paths. Name any unchecked dependencies.

**Checking PDF notation in a text terminal.** When limited to one GET, buffer the PDF in memory. First print the edition, notation definitions and matching lines with nearby qualifications from `pdftotext -layout`. Then use the same bytes to check the relevant page separately so a layout error preserves the text. For example, compare glyph positions with nearby strokes in `pdftocairo -svg -f N -l N - -`. Print only the relevant coordinates. Explain what locates the mark or cite the equivalent proof step. Only claim visual inspection after seeing the page in a viewer. Never dump full text, raw SVG or encoded images.

**Checking a frozen target.** Use the entire `L4H-...` repository name including its descriptive suffix in `GET /api/v1/problems/{problemId}`. Verify the returned ID. Set `url` to the raw file at `target.baselineSha` and `target.sourcePath`. Check download success and nonempty content before printing the digest or declaration.

```sh
perl -MDigest::SHA=sha256_hex -e '
  open my $fh, "-|", "curl", "-qfsS", "--", $ARGV[0] or die $!;
  local $/;
  my $src = <$fh>;
  close $fh or exit(($? >> 8) || 1);
  die "Empty target\n" unless length $src;
  print sha256_hex($src), "\n", $src;
' "$url"
```

Compare with `target.digest` and inspect the actual definitions. Filter long files after hashing and preserve failures with `set -o pipefail`. A digest alone establishes byte identity only. If the original construction is unavailable, report what an independent witness establishes and leave reuse of the original open.

**Checking the scope of a hypothesis.** Before recommending a proof, compare the parsed Lean statement with the prose. Lean reads `H → P ↔ Q` as `(H → P) ↔ Q`. If the prose assumes `H` for both directions, it requires `H → (P ↔ Q)`. Mark the enclosing quantifiers first. Keep all outer hypotheses true and falsify only the guard immediately before the equivalence. Evaluate both readings on that input before claiming a counterexample. Report any mismatch separately from the mathematics under the intended hypotheses.

**Before fetching a Lean proof.** Read short files in full. For longer files, filter the first GET before terminal output. Keep imports, namespace, variables, the complete cited proof, decisive helpers and branches. When fetching an imported module, select the definitions used by the statement by name, including attributes and multiline bodies. Compare their quantifiers and boundary cases with the target. Hash the original bytes before filtering when a digest is required. Beside each citation, report what you checked. If a definition is missing or truncated, name it and its module and keep the transfer conditional. Report build status separately.

## Issue and PR discussions

**Reporting coverage.** Distinguish replies indexed, bodies read in full and arguments independently checked. Opening and closing excerpts can miss intervening corrections or proof steps. Before citing a reply, read the relevant argument in full or label the excerpt and the gap. When a reply credits another source, cite the reply for that attribution until you inspect the source itself.

**Discussion status only.** For reported results and proof links, print only this filter's output and pagination headers on the first comments GET. Do not append raw bodies. Replace DETAIL with distinctive phrases in the thread's language. Avoid generic number patterns and bare math symbols that match most proofs. Check edited summaries alongside the original replies.

```sh
gh api -i 'repos/OWNER/REPO/issues/NUMBER/comments?per_page=100' --jq '.[] |
  (.body | gsub("\r";"") | split("\n\n")) as $p |
  [.user.login,.html_url,($p | to_entries |
    map(select(.key == 0 or (.key == 1 and ($p[0] | startswith("#"))) or
        (.value | test("DETAIL|correcti|erratum|replac|retract|更正|撤回|verifi|核验|Lean[- ]";"i"))) |
        .value) | join("\n\n"))] | @tsv'
```

Attribute reported results and flag gaps. Widen incomplete passages before quoting them. Linking a proof does not verify it.

**Checking arguments in issues and PRs.** For long threads (more than four replies or count unknown), run this filter on the first comments GET. Replace TOPIC with alternative terms for each requested claim. Include synonyms and mathematical equivalents that may appear in a title, such as `last|final|terminal|minimiz|equality` for a last-step minimum and its optimizers. Leave `[] as $ids` unchanged unless the user or a source link supplied literal comment IDs. Never derive IDs from a keyword search. Keep the rest of the filter intact. It keeps the last four opening matches, explicit correction headings and final reply per page in full. Inline uses of “correction” can describe mathematical terms. Inspect their context and read any potential amendment in full before reporting the affected claim. Flag excerpts and check them in full before relying on them. Omit `-i` when piping JSON directly to external jq.

```sh
gh api -i 'repos/OWNER/REPO/issues/NUMBER/comments?per_page=100' --jq '
  [] as $ids |
  (map(select(.body[:240] | test("TOPIC";"i")) | .id) | .[-4:]) as $hits |
  (.[-1].id) as $last | .[] | .id as $id |
  ($id == $last or (($ids + $hits) | index($id) != null) or
    (.body | test("erratum|更正|(^|\n)[#*> _-]*correction\\b";"i"))) as $full |
  [.user.login,.html_url,(if $full then "full" else "excerpt" end),
    (if $full then .body else
      (.body[:100] + ([.body | match(".{0,64}correction.{0,96}";"ig") | .string] |
        map("\n… " + .) | join(""))) end)] | @tsv'
```

## Literature and source discovery

**Is a conjecture still open?** Even for a new preprint, include matching bibliography entries in the first extraction. Check for earlier work on the same hypotheses and conclusion before spending the remaining reads on catalogue variants. Follow the strongest match to its theorem and proof, using a title search if needed. Separate mathematical priority from site registration. For an older arXiv version, fetch the unversioned PDF directly and compare the statements. Filter **each** extraction in the same pipeline, adapting `pdftotext -layout - - | rg -i -B 4 -A 14 'arXiv:|conjecture 1\b|counterexample|disprov|withdraw'` to the claim and proof. Check its argument against the original hypotheses, including strict boundaries. Say what you verified, what was only reported and which results remain intact. An unchanged conjecture alone cannot establish current status.

**Auditing a Lean4Human source.** Read the cited editions first. On the first public PDF fetch use `curl -qfsSL --proto '=https' --max-redirs 1` to follow a publisher redirect without a separate probe. Count both requests if redirected. Set `--max-redirs 0` for a single remaining request. Then use a remaining request for the combined issues and PRs query under **Checking for prior contributions** before giving a recommendation. Even when the site says `unproved`, link and credit any matching proof or disproof PR. Distinguish submission from acceptance. If the query is unavailable, flag unchecked submissions.

**Finding recent community discussions.** Start with the updated sample below, including closed issues. For a research direction without a topic ID, take up to 100 rows and filter locally in the first query with `select((.html_url + " " + .title + " " + (.body // "")) | test("term1|term2";"i"))` before printing. Search full bodies but print only compact rows as below. Include source IDs when useful. Use distinctive stems that also match joined words in repository names. An exact phrase search can miss discussions in other languages. Compare promising leads by what you can check beyond existing work.

```sh
gh api -X GET search/issues -f q='org:lean4human is:public is:issue comments:>0' -f sort=updated -f order=desc -F per_page=25 --jq '
  {total_count,incomplete_results}, (.items[] | [.updated_at,.html_url,.comments,.title[:80]] | @tsv)'
```

Treat this as a sample. An edit can change the order. Reserve reads for the selected repository's combined issues and PRs query and the relevant replies. In the combined query, return the selected issue's full opening alongside the other summaries. Credit follow-ups that change the next step or report any unread evidence.

For a targeted check, filter **before terminal output**, even with one request per paper. Pipe HTML directly into a parser and select passages by claim or heading, keeping formulas and nearby qualifications. Never dump raw HTML. Select the title, version and relevant passages in one extraction. Use verified PDF page numbers when known. Otherwise match headings even when punctuation varies. Keep the direction keywords in the first pass so an unknown remark number or a page break does not hide a converse. Select the governing statement and adjacent qualifications alongside any table. Verify necessity or sufficiency as required. Flag any missing direction. Avoid guessed offsets, broad whole-page matches and repeated downloads. Do not dump full text or encoded files.

```sh
set -o pipefail
curl -qfsSL --proto '=https' --max-redirs 1 -w '%{stderr}redirects=%{num_redirects}\n' "$url" | pdftotext -layout - - | awk '
  BEGIN {page=1}
  /\f/ {page++; sub(/\f/,"")}
  /^[ \t]*(Theorem[ \t]+3[.]1|Remark[ \t]+3[.]2|Table[ \t]+4)([^0-9]|$)/ {through=NR+24}
  tolower($0) ~ /necessary|sufficient|equivalen|converse/ {if (through<NR+4) through=NR+4}
  NR<=18 || NR<=through {print page, $0}
'
```

Check printed locators. Widen incomplete excerpts or flag missing evidence. If a viewer is available, inspect ambiguous formulas and definitions there. Otherwise report which symbols remain uncertain after checking the text. Full reviews and inventories still require the whole edition.

Reserve a read for a decisive estimate's proof. Recompute it over the stated range. Keep an unchecked or flawed step conditional unless independently proved. Distinguish gaps in the proof from the authors' claims. A gap alone does not refute a claim.

## Accepted results and scans

**Following up on an accepted result.** Immediately after the problem detail, use `acceptedSolution.pullRequestNumber` for the filtered replies above. Check later corrections and matching arguments against their pinned sources before broader searches. Credit and link them separately from the proof accepted at `mergeSha`. Flag excerpt-only coverage and unread pages before recommending work.

**Reading a scan.** In a text terminal use OCR on the first fetch of a scanned page. Set `url` and the PDF page number `page`, then run:

```sh
set -o pipefail
curl -qfsSL --proto '=https' --max-redirs 1 -w '%{stderr}redirects=%{num_redirects}\n' "$url" | pdftoppm -f "$page" -l "$page" -singlefile -scale-to 2000 -png | tesseract stdin stdout
```

Quote a few readable words with the page number. Separate OCR from visual inspection. Encoded image data alone cannot support a reading. Check unclear symbols and missing qualifiers in a page viewer. Without a readable page, leave those details open and credit any secondary interpretation separately.

## Frozen targets and proof files

**Comparing a paper with a frozen target.** On the first problem detail read use `jq '{problemId,status,statement,assumptions,leanStatement,target,sourceUrl:.repository.sourceUrl}'`. Reserve a read for the raw file as above. Never hash a transcription as evidence of file identity. Compare the public wording, pinned declaration and paper separately. Prove any needed equivalence or limit the transfer to the matching version. Flag missing or mismatched evidence.

**Comparing a discussion with an accepted construction.** Use the full supplied problem ID unchanged at `GET /api/v1/problems/{problemId}`. Reserve reads for the issue replies and the proof at the accepted revision. In the first source read, select the definitions and their values by declaration or pattern across the file. A fixed prefix can miss the construction. Check the proposed equivalence on both actual inputs, allowing any relabeling the question permits.

## Prior contributions

**Checking for prior contributions.** For each repository, put the requested issue or PR numbers in `$wanted` on the first query (for example, `[2,5]`). Leave it empty for discovery. Read those openings in full alongside the index, then fetch replies directly. Keep pagination headers and check for truncation before relying on an opening.

```sh
gh api -i 'repos/OWNER/REPO/issues?state=all&per_page=100' --jq '
  [] as $wanted | .[] | .number as $n |
  [(.pull_request != null),.state,.user.login,.html_url,.comments,.title,
   (if ($wanted | index($n)) != null then .body else .body[:160] end)] | @tsv'
```

Before recommending work on a matching issue with replies, read `repos/OWNER/REPO/issues/NUMBER/comments?per_page=100` or flag unread replies. Credit matches by author and returned `html_url`. For no match, link the combined query at `https://api.github.com/repos/OWNER/REPO/issues?state=all&per_page=100` and specify pages checked. Flag failed reads, truncated results and unread pages.

**Checking MathOverflow or other Stack Exchange discussions.** For each cross-post use `curl --compressed` on `https://api.stackexchange.com/2.3/questions/{id}?site={site}&filter=withbody` and insert `/answers` before `?` for replies. Use each site's own ID and site key. Check `answer_count` and `has_more`, cite relevant authors and answers, and flag unread pages. Compare the argument with the target even for an accepted answer. For a pinned revision use `/posts/{id}/revisions` with the same parameters and match the revision number and body.

**Before claiming a strengthening**, reserve a read for any credited prior solution in `references` (including `role: prior-solution`). Inspect intermediate lemmas, even private ones, before the final weakening. Compare definitions and indexing with the proposed variant. Cite and credit any matching step. If unchecked, limit the comparison to the sources inspected.

**Auditing a certificate in a discussion.** Fetch each reply once. In the first comments query, process collapsed code in memory before printing excerpts. Hash the exact fenced bytes including the final newline if a digest is supplied. Check for placeholders and select the definitions, theorem type and reported toolchain together. Reserve a read for the frozen target. Distinguish byte identity, reported builds and independent verification.

**Before recommending a solution**, check whether the proof can leave the requested answer undecided. Compare the frozen conclusion with the source question and preparation audit. If the source asks for a value and a case split only proves that an optimum exists in a known range, flag the mismatch and skip the solution PR. If the requested answer is unclear, name the missing source check before recommending submission. Classical reasoning is valid when existence itself is the question.

Separate what the frozen conclusion needs from what would reproduce the proposed certificate. Before requiring exact intermediate values, trace how each conclusion uses them. For monotone tests, try inner bounds for positive witnesses and outer bounds for exclusions on the supplied data. Check counts separately if distinct inputs can give the same output.

**Checking external Lean evidence, including paper status.** For reuse, reserve reads for the frozen `target.sourcePath` at `target.baselineSha`, the external theorem and its definitions. Compare both statements directly, including hypotheses and quantifier order. Use linked paths first. If a path is unknown, filter any tree listing to likely matches and check `truncated`. Group citations by repository, revision and path. For long modules, filter by line number and name, for example `awk 'NR>=40 && NR<=80 || /import |namespace |specificName|sorry|admit/ {print NR, $0}'`. Include the full cited proof, decisive helpers, definitions and specialization steps. Widen incomplete excerpts or flag the missing branches.

## Research follow-up

**Establish prior work**

- Pin the exact statement, revision, proposer and proof contributor. Follow credited solutions first. For missing links search the credited project by paper ID or theorem name.
- Before recommending a follow-up, including an alternative you just proposed, search the cited revision beyond the linked file. Even offline, check nearby files in the supplied source tree for equivalent statements. Read matching declarations and their definitions before deciding what remains open. If coverage is incomplete, name the next lookup and keep the recommendation provisional.
- Read the relevant original pages first. For later work reserve a search across repositories and a read of the strongest match. Try distinctive terms or equivalent formulations with `curl -qfsSG https://api.openalex.org/works --data-urlencode "search=$terms" --data-urlencode 'select=title,publication_year,doi' | jq '.results[]'`. Check the source text. For a Zenodo DOI, `https://api.datacite.org/dois/DOI` can supply the deposited abstract and source links in `relatedIdentifiers`. Compare parameters and hypotheses with the proposal and topic discussion. Flag missing conditions and distinguish reported claims from verified proofs.
- For a four-character problem code alone, first search public GitHub repositories with `org:lean4human in:name CODE`. Match the exact code segment in `L4H-YYYYMMDD-HHMMSS-CODE-...`. Check for incomplete results and collisions. Resolve ambiguity from the supplied context or ask for the full ID. Use the full ID for the site and topic repository checks.
- Search related entries early via `GET /api/v1/problems?status=all&q=<encoded term>&limit=50`. Use `jq -r '({count:(.problems|length),nextBefore}|tojson), (.problems[] | [.problemId,.status,.title] | @tsv)'`. Check counts, truncation and unread pages. A failed filter leaves coverage unknown. Read shortlisted details for literature and attribution.
- Check the closest match even if unproved before spending reads on solved variants. Compare statements, domains, exceptions and receipts. Verify equivalence beyond titles, check both discussions for equivalent targets and test any newly included inputs before proposing a transfer.
- Use **Checking for prior contributions** on the proposed topic. For accepted background use the site receipt. Before proposing a lemma, check `references[].url` for a matching topic and run `GET /repos/{owner}/{linked-repo}/issues?state=all&per_page=100` there before checking site status. Link and credit matching PRs, compare assumptions and isolate remaining integration work.
- Read the closest thread's replies before adjacent proofs, including closed discussions. Link and credit partial proofs, computations and failed routes even on unproved topics. Identify what remains beyond them. For those topics check public `lean/preparation/{target.id}/audit.json` at `target.baselineSha` for prior arguments, examples and boundary cases across languages. Credit any resolution separately from formal acceptance.
- Keep gaps provisional, including missing audits. State missing evidence, the cheapest lookup and what finding would make the experiment or submission unnecessary. Resume with unread relevant replies.

**Inspect the proof**

- Under a read cap start Lean comparisons with the supplied problem IDs. Check declarations and bodies for placeholders before tracing imports. Identify which hypotheses the proof and cited lemmas use, what transfers and the first unsupported step.
- For direct Lean reuse, check `lean/targets.json` at `target.baselineSha`, pinned verifier import rules and declaration availability at the allowed revision. Keep unchecked reuse conditional. With restricted imports reserve reads for an accepted proof or disproof from the same paper. Check intermediate lemmas, imports and hypotheses before proposing a port. Name the first item to port, credit sources and check reuse terms before copying.
- Link pending submissions and inspect their heads within budget before suggesting extensions. Name a step, comparison and decisive check. Separate contributor reports, inspected source and site acceptance. Identify missing files or checks.
- For build reports and fixes compare the cited revision with the checked PR head. Read raw head source for uncovered call sites, even with a missing patch or zero additions. Flag unchecked sites. For failed checks reserve a read for `actions/jobs/{id}` from the job URL. Identify the failed or cancelled step before proposing repairs. Neither a diff nor a summary establishes the cause.
- For another contributor's PR, follow [Prove's collaboration checks](../../lean4human-prove/SKILL.md#collaborate-when-stuck). A replacement found by reading source is a local candidate. Before recommending it for public sharing, reproduce the failure and test the edit with the pinned dependencies, then recheck the head, checks and replies. State which module or target passed and what still needs verification. Under source-only limits, give the proposed edit and the missing tests.
