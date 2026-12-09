// Display-only parser. Cryptographic and ledger verification is performed by the CLI.
export const MAX_REVIEW_BYTES = 256 * 1024;
export function parseReview(text) {
  if (typeof text !== 'string' || new TextEncoder().encode(text).length > MAX_REVIEW_BYTES) throw Error('Review file exceeds limit');
  const r = JSON.parse(text);
  const digest = s => typeof s === 'string' && /^[a-f0-9]{64}$/.test(s);
  const id = s => typeof s === 'string' && /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$/.test(s);
  if (!r || r.Schema !== 'SWP-research-review-v1' || r.State !== 'champion_retained' || !['reject','defer','request_research'].includes(r.Decision) || !id(r.Scope) || !id(r.RunID) || !Number.isInteger(r.Sequence) || r.Sequence < 1 || r.Sequence > 1024 || ![r.PolicySHA,r.Head,r.GradeSHA,r.FrozenSHA,r.Reviewer].every(digest) || typeof r.Signature !== 'string' || !/^[a-f0-9]{128}$/.test(r.Signature) || typeof r.Reason !== 'string' || !r.Reason.trim() || new TextEncoder().encode(r.Reason).length > 1024 || !id(r.Candidate?.Kind) || !Array.isArray(r.Datasets) || r.Datasets.length !== 3) throw Error('Unsupported research review');
  const ids = new Set(), hashes = new Set();
  const datasets = r.Datasets.map(d => {
    if (!id(d?.Dataset?.ID) || !digest(d.Dataset.SHA) || !Array.isArray(d.Horizons) || d.Horizons.length !== 3 || ![d.PointGate,d.CoverageGate,d.DescriptiveCIGate].every(x=>typeof x==='boolean')) throw Error('Malformed dataset');
    if (ids.has(d.Dataset.ID) || hashes.has(d.Dataset.SHA)) throw Error('Duplicate dataset identity');
    ids.add(d.Dataset.ID); hashes.add(d.Dataset.SHA);
    const metrics = d.Horizons.map((h,i) => {
      if (h?.Baseline?.Horizon !== [1,4,12][i] || h?.Candidate?.Horizon !== [1,4,12][i] || ![h.Baseline.MAE,h.Candidate.MAE,h.Candidate.Coverage].every(x=>Number.isFinite(x)&&x>=0) || h.Candidate.Coverage>1) throw Error('Malformed horizon');
      return {horizon:h.Baseline.Horizon,baseline:h.Baseline.MAE,candidate:h.Candidate.MAE,coverage:h.Candidate.Coverage};
    });
    return {id:d.Dataset.ID, point:d.PointGate, coverage:d.CoverageGate, interval:d.DescriptiveCIGate, metrics};
  });
  return {run:r.RunID,scope:r.Scope,sequence:r.Sequence,head:r.Head,grade:r.GradeSHA,frozen:r.FrozenSHA,candidate:r.Candidate.Kind,decision:r.Decision,reason:r.Reason,datasets};
}
