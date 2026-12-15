# Paper supplements

Use the selected deployment (default `https://lean4human.org`) and the user's language. Check only the needed operations in its `/api/openapi.json`. If unavailable or incompatible, report that gap and keep any draft or pending handle. Never change the inventory, tree, correction, review, dispatch or scoring workflow. A pending supplement goes directly to [recovery](#verify-or-recover-one-request).

## Find public gaps on request

Skip discovery for a known target. For a public search use anonymous `GET /api/v1/paper-discovery`, for example `?locale=zh&category=math.NT&missing=authors`. Other `missing` values are `abstract`, `categories`, `source`, `inventory` and `problems`. No DOI is valid. Send only public terms. Use `q` for identifiers, `authorId` for ORCID and `primaryOnly=true` for a primary category. Repeated authors must all match. Repeated tags within a group are alternatives. Distinguish `workSubject` from `problemSubject`. One problem must satisfy all problem groups.

Read `works`, `total` and `nextCursor`. Pass the cursor as `cursor` with unchanged filters only when another page is needed. Request `facet` only for needed groups and use their option keys. Keep errors distinct from empty results. For a selected work open `GET /api/v1/paper-discovery/{id}` with the same filters. Report these limits on the evidence.

- Check `missing`, `matchKind` and `matchSource`. A citation or related identifier cannot establish identity. Keep `requestedVersion` separate from the edition that supplied the evidence. Use `matchedProblemCount` for the count and `matchedProblemIds` for up to five examples.
- Trace `metadataSource` and detail `supplements` to a visible `sources` entry by round or tree and revision. Keep each problem's own sources and locators separate. Attribute fields to that original. Leave unsupported facts unknown. Never infer private holdings or fetch external links to fill gaps.

End a search here. A gap grants no permission to claim, review or edit. Without an owned Paper, offer only existing routes. For a source alone, point to fixed-edition submission. For another person's round, mention correction only with `canComment`, or a separate revision only with `canProposeRevision`. Otherwise stay read-only. A successor can supplement only their own new round.

## Verify one original

Require explicit user authority for this Paper, action and fields before writing. A submission, revision, discovery or continuous run alone grants none. Reuse [personal connection setup and disclosure](../../lean4human-participate/SKILL.md#verify-the-participants-connection). Keep the origin, verified account and connection fixed for all private requests. Respect approval, draft, license and visibility restrictions. Use only authorized evidence from the user and the pinned original. Keep private material and reviewer identities out of public output.

Match the original receipt on that account. Reuse a verified result from this operation when sufficient. Choose exactly one pair.

| Original | Evidence required | Latest supplement query |
| --- | --- | --- |
| Inventory | Authenticated `GET /api/v1/papers/{id}` with `isOwner=true`, matching round ID, edition and exact `sourceSha256` | `?roundId=…&sourceSha256=…` |
| Chapter tree | Owner manifest from `GET /api/v1/account/paper-trees/{id}?revision=…` matching the exact tree and positive revision | `?treeId=…&revision=…` |

Stop on mismatch or missing proof. Never substitute a newer revision, author name, DOI, public `workId` or caller-supplied owner. Use `readPaperSupplement` (GET) and `savePaperSupplement` (POST) at `/api/v1/account/paper-supplements`. Before a new change, GET the latest with that pair. Check the returned target and use its `version` as `expectedVersion`, even after withdrawal. Only for an independently verified first submission on a supported deployment with no existing supplement (404), use 0. A 404 alone cannot establish ownership or absence. For a read-only request return the result here.

## Write separately

Prepare a private `supplement.json`. Put a fresh lowercase UUID `requestId`, `expectedVersion`, the exact target pair and [agentDisclosure](../../lean4human-participate/SKILL.md#include-the-participating-agents-in-the-original-submission) at the top level. Include only fields accepted by the deployed operation. Never append these changes to `inventory.json`.

For a save, add top-level `metadata`. This replaces the entire object. For a partial edit start with the current owner's metadata for this exact original and preserve every unaffected field. Hold the draft if the replacement would drop unverified data. Omit unsupported claims. All metadata fields are optional.

| Fields | Evidence and format |
| --- | --- |
| `title`, `abstract`, `journal`, `genre`, `language`, `evidenceUrl` | Strings from the pinned edition. Use HTTPS links and include the original abstract only when permitted. |
| `submittedDate`, `revisedDate` | Calendar dates in `YYYY-MM-DD`. Revision cannot precede submission. |
| `authors` | Ordered array of `{name, orcid?}`. Preserve spelling. Include an ORCID only with evidence for that author. |
| `categories`, `subjects`, `objects`, `methods`, `msc` | Distinct strings per array. Preserve original arXiv codes with primary first. Use stable problem subject keys for the work. Cite evidence for objects, methods actually used and explicit MSC codes. |
| `references` | Array of `{citation, url?}` with HTTPS links when supplied. Keep related editions and cited DOIs distinct from the primary DOI. |
| `doi` | Optional primary identifier. Omission preserves it. To clear it explicitly omit `doi` and set top-level `clearDoi: true`. Only the registering original can change or release a shared registration. |

To withdraw an active supplement, use a new request with the current version and top-level `withdraw: true`. Omit both `metadata` and `clearDoi`. Withdrawal leaves the registration and original Paper intact.

Recheck authorization before sending. Save the exact serialized request and route privately before POST. Use the verified personal connection and retain any approval handle separately.

```sh
nyxid proxy request "$paper_slug" api/v1/account/paper-supplements --via-service "$paper_connection" \
  --method POST --header 'Content-Type:application/json' --data @supplement.json --output json
```

## Verify or recover one request

Use the original [verified personal route](../../lean4human-participate/SKILL.md#verify-the-participants-connection). After a 200 or an unknown outcome, GET `/api/v1/account/paper-supplements?requestId=…` with only the saved request ID. Never substitute the latest version, public discovery, the original submission or a new key. On a changed account or origin, hold the request for its original route.

- Compare the 200 receipt with the saved request and any POST result. Check `requestId`, target pair, `workId`, `version` (expected plus one), `withdrawn`, `metadata` and `doiRegistered`. Account for preserved DOI, normalized bare lowercase DOI and canonical ORCID. Withdrawal requires `withdrawn=true` and `metadata=null`. Report this historical result separately from the original receipt. A private proposal reserves no number. Registration after publication needs a separately authorized new request.
- A 404 means unknown or inaccessible. Keep an unresolved request pending. Only after this lookup, with continuing authority, verified owner and original, active identical-request deduplication and no outstanding approval, may recovery replay the exact saved supplement once. Keep the same key, version, disclosure and payload. Reconcile that attempt by ID. Stop on mismatch or further uncertainty. Never poll or resubmit the manuscript.
- On 400 check the input and original. On 409 `doi_in_use` report the conflict without identifying another owner. On 409 `paper_supplement_conflict` check for a stale version, reused key or disallowed change. Never overwrite a concurrent edit. A corrected, authorized change starts from a fresh owner read and a new ID after resolving the previous attempt.
