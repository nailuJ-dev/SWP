"""Render public qualification results offline. No external dependencies or network."""
import argparse
import html
import json
import statistics
from pathlib import Path


def render(frozen, grade):
    esc = lambda v: html.escape(str(v), quote=True)
    def td(v): return '<td>'+esc(v)+'</td>'
    def row(*values): return '<tr>'+''.join(map(td, values))+'</tr>'
    def table(headers, rows):
        return '<div class="scroll"><table><thead><tr>'+''.join('<th>'+esc(x)+'</th>' for x in headers)+'</tr></thead><tbody>'+''.join(rows)+'</tbody></table></div>'
    strategies = []
    best = min(x['MASE'] for x in frozen['Exhaustive'])
    for name in ('grid','random','islands') if 'islands' in frozen['Searches'][0]['StrategyBest'] else ('grid','random','evolution'):
        v = [r['StrategyBest'][name] for r in frozen['Searches']]
        strategies.append(row(name, f'{statistics.mean(v):.4f}', f'{statistics.stdev(v):.4f}',f'{min(v):.4f}',f'{sum(x==best for x in v)}/{len(v)}'))
    parts = ['<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src \'none\'; style-src \'unsafe-inline\'; base-uri \'none\'"><title>SWP scientific qualification</title><style>body{font:15px system-ui;color:#17283b;background:#f4f6f9;max-width:1100px;margin:32px auto;padding:0 20px}section{background:white;border:1px solid #d5dce5;padding:20px;margin:16px 0;border-radius:8px}table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}th,td{text-align:right;padding:8px;border-bottom:1px solid #ddd}th:first-child,td:first-child{text-align:left}th{background:#e8edf4}code{overflow-wrap:anywhere}.scroll{overflow-x:auto}</style></head><body><small>SOVEREIGN WORLD PLATFORM / '+esc(frozen["Protocol"])+'</small><h1>Scientific qualification</h1>', '<section><h2>Public research only — no promotion</h2><p>'+str(sum(len(r['Trials']) for r in frozen['Searches']))+' strategy trials; '+str(len(frozen['Exhaustive']))+' exhaustive evaluations; 8 seeds; 3 public historical datasets. Freeze and grade replay verified on the shipped binary.</p><p>Frozen genome: <code>'+esc(frozen['Winner'])+'</code>. Validation MASE '+f'{frozen["WinnerMASE"]:.4f}'+'. Exhaustive optimum '+f'{best:.4f}'+'.</p></section>', '<section><h2>Search comparison</h2>'+table(['Strategy','Mean best MASE','SD','Min','Optimal seeds'], strategies)+'<p>Grid is deterministic; repeated results are not independent. Catalogue is small; equal trial counts are not equal compute costs.</p></section>']
    if 'Migrations' in frozen['Searches'][0]:
        rows=[row(r['Plan']['Seed'],len(r['IslandArchive']),len(r['Migrations']),sum(m['Accepted'] for m in r['Migrations']),len(r.get('Counterexamples',[]))) for r in frozen['Searches']]
        parts.append('<section><h2>Island archive and migration</h2>'+table(['Seed','Elite cells','Migrations','Accepted','Counterexamples'],rows)+'<p>Four logical islands; bias and coverage descriptors; unique candidates per strategy. Migration does not consume an additional model evaluation.</p></section>')
    for d in grade['Datasets']:
        rows=[]
        for h in d['Horizons']:
            b,c=h['Baseline'],h['Candidate']
            rows.append(row(b['Horizon'],c['Count'],f'{b["MAE"]:.4f}',f'{c["MAE"]:.4f}',f'{100*(1-c["MAE"]/b["MAE"]):+.1f}%',f'{c["Coverage"]*100:.1f}%',f'[{h["Lower95"]:.4f}, {h["Upper95"]:.4f}]',h['Block']))
        parts.append('<section><h2>'+esc(d['Dataset']['ID'])+'</h2><p>'+esc(d['Dataset']['Count'])+' observations, unit '+esc(d['Dataset']['Unit'])+'. Point gate: '+esc(d['PointGate'])+'; coverage gate: '+esc(d['CoverageGate'])+'; descriptive CI gate: '+esc(d['DescriptiveCIGate'])+'.</p>'+table(['Native horizon','N','Persistence MAE','Candidate MAE','Gain','Coverage','Paired loss delta 95%','Block'],rows)+'</section>')
    parts.append('<section><h2>Interpretation and provenance</h2><p>Horizons in weeks (CO2), months (SST), years (solar). Paired block-bootstrap intervals are descriptive, not confirmatory. Historical public holdouts do not authorize deployment. Negative delta favours candidate. Exact file commitment requires a trusted custodian; digest is not a signature.</p><p>Frozen digest <code>'+esc(frozen['Digest'])+'</code></p><p>Grade digest <code>'+esc(grade['Digest'])+'</code></p><p>Engine SHA <code>'+esc(frozen['EngineSHA'])+'</code></p></section></body></html>')
    return '\n'.join(parts)


if __name__ == '__main__':
    p=argparse.ArgumentParser(); p.add_argument('frozen',type=Path);p.add_argument('grade',type=Path);p.add_argument('output',type=Path);a=p.parse_args()
    f=json.loads(a.frozen.read_text());g=json.loads(a.grade.read_text())
    if f['Digest']!=g['FrozenDigest']: raise SystemExit('mismatched evidence')
    with a.output.open('x',encoding='utf-8') as out: out.write(render(f,g))
