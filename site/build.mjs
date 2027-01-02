// Builds the website into site/dist: the front page from index.src.html, and
// one docs page per file in docs/ plus the changelog.
//   npm ci && npm run build
import { Marked } from "marked";
import fs from "node:fs";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const src = `${here}../docs`;
const out = `${here}dist`;
const GH = "https://github.com/cvou7/murmur";

fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });
for (const f of ["base.css", "docs.css", "img"]) fs.cpSync(here + f, `${out}/${f}`, { recursive: true });

// ---- Front page ----
// The intro cuts the wall of covers along the wavy edge between the icon's two
// colours. The edge is read from the icon itself, so a new icon gives a new cut.
{
  const icon = fs.readFileSync(`${here}img/icon.svg`, "utf8");
  const cream = icon.match(/<path d="([^"]*)" fill="#ece5d3"/)[1];
  const pts = [...cream.matchAll(/[ML]\s*(-?[\d.]+) (-?[\d.]+)/g)].map((m) => [+m[1], +m[2]]);
  // The wavy side is the first run of close points.
  const end = pts.findIndex((p, i) => i && Math.abs(p[1] - pts[i - 1][1]) > 6);
  const wave = pts.slice(0, end < 0 ? pts.length : end).sort((a, b) => a[1] - b[1]);
  // The whole wave fits the screen's height; its ends run on straight past it.
  const h = wave.at(-1)[1] - wave[0][1];
  const on = (a, b, d) => [b[0] + ((b[0] - a[0]) / (b[1] - a[1])) * d, b[1] + d];
  const edge = [on(wave[8], wave[0], -0.12 * h), ...wave, on(wave.at(-9), wave.at(-1), 0.12 * h)];
  const MID = 542; // the icon's centre
  const WIDE = 1.95; // how much wider than in the icon the wave swings
  const y0 = edge[0][1], len = edge.at(-1)[1] - y0;
  const n = (x) => +x.toFixed(2);
  const half = (left) => {
    const cut = edge.map(([x, y]) => `calc(50% + ${n(((x - MID) / len) * WIDE * 124)}vh${left ? " + 1px" : ""}) ${n(((y - y0) / len) * 100)}%`);
    return `polygon(${(left ? ["0 0", ...cut, "0 100%"] : ["100% 0", ...cut, "100% 100%"]).join()})`;
  };
  // The cut as a thin shape, pointed at both ends unless `even`.
  const blade = (w, off = 0, even = false) => {
    const f = (s) => edge.map(([x, y]) => `${((x - MID) * WIDE + off + ((s * w) / 2) * (even ? 1 : Math.sin(Math.PI * Math.min(1, Math.max(0, (y - y0) / len))) ** 0.6)).toFixed(1)} ${y.toFixed(1)}`);
    return `M${[...f(-1), ...f(1).reverse()].join("L")}Z`;
  };
  const licence = (l) => `<a href="https://creativecommons.org/licenses/${l.split(" ")[1].toLowerCase()}/${l.split(" ")[2]}/">${l}</a>`;
  const credits = JSON.parse(fs.readFileSync(`${here}credits.json`, "utf8"));
  const values = {
    GAP: blade(5, 0.6, true),
    CUT: blade(2.8),
    CUT2: blade(1.6, 3.2),
    VB: `-100 ${y0} 200 ${len.toFixed(1)}`,
    SW: `${((124 * 200) / len).toFixed(1)}vh`,
    SM: `${((-62 * 200) / len).toFixed(1)}vh`,
    A: half(true),
    B: half(false),
    CREDITS:
      credits.map((c) => `<li><a href="${c.url}">${c.title}</a> by ${c.artist}${c.cover ? `, ${c.cover}` : ""}. ${licence(c.license)}.</li>`).join("\n") +
      `\n<li><a href="https://archive.org/details/78_koj-no-tsuki-moon-on-ruined-castles_yoshie-fujiwara_gbia0260394b">Kōjō no Tsuki</a> sung by Yoshie Fujiwara, 1925 record label from the Internet Archive. Words by Doi Bansui, 1901. Both public domain. The English lines are ours.</li>`,
  };
  const page = fs.readFileSync(`${here}index.src.html`, "utf8").replace(/\{\{(\w+)\}\}/g, (_, k) => {
    if (!(k in values)) throw new Error(`index.src.html asks for {{${k}}}, which build.mjs doesn't make`);
    return values[k];
  });
  fs.writeFileSync(`${out}/index.html`, page);
}

// ---- Docs ----
const pages=[['getting-started','Getting started'],['features','Features'],['browser-extension','Browser extension'],['moving-and-backup','Backing up and moving'],['faq','Questions and problems'],['scope','What Murmur is and isn’t'],['whats-new','What’s new']];
// pictures shown under a heading: change the file here or replace it in img/
const pics={'getting-started':{'Play something':['lib.webp','A playlist in Murmur with the playing song beside it']},features:{'Keeping it':['i-keep.webp','Murmur asking whether to download the songs just added'],'Finding music':['s-disc.webp','New releases in Discover'],'Playing it':['ly-english.webp','Lyrics in full screen with romaji and an English translation'],'Playlists':['i-list.webp','A playlist in the library'],'Ratings, battles and stats':['s-year.webp','A song at number one in Stats']}};
const slug=s=>s.toLowerCase().replace(/<[^>]*>|&[^;]+;/g,'').replace(/[^\p{L}\p{N}\s-]/gu,'').trim().replace(/\s/g,'-');
const nav=`<nav><a class="brand" href="../index.html"><img src="../img/icon.svg" alt="">Murmur</a><a class="hide" href="../index.html#features">Features</a><a href="getting-started.html">Docs</a><a href="${GH}">GitHub</a></nav>`;
fs.mkdirSync(out+'/docs',{recursive:true});
// the shortcut table's first column as keys
const keys=h=>h.replace(/(<th>Key<\/th>[\s\S]*?<\/table>)/,t=>t.replace(/<tr><td>(.*?)<\/td>/g,(_,k)=>'<tr><td>'+k.split(' and ').map(c=>c.split('+').map(x=>`<kbd>${x}</kbd>`).join(' ')).join(' and ')+'</td>'));
const index=[],plain=h=>h.replace(/<[^>]+>/g,' ').replace(/&#39;/g,"'").replace(/&quot;/g,'"').replace(/&gt;/g,'>').replace(/&lt;/g,'<').replace(/&amp;/g,'&').replace(/\s+/g,' ').trim();
pages.forEach(([f,name],n)=>{const heads=[];
 const m=new Marked({renderer:{
  heading({tokens,depth}){const h=this.parser.parseInline(tokens),id=slug(h);if(depth==2)heads.push([id,h]);const p=depth==2&&pics[f]?.[h];return `<h${depth} id="${id}">${h}</h${depth}>`+(p?`<img class="pic" src="../img/${p[0]}" alt="${p[1]}" width="2000" height="1250" loading="lazy">`:'')+'\n'},
  link({href,tokens}){const x=href.match(/^(?:\.\/)?([\w-]+)\.md(#.*)?$/);if(x)href=pages.some(p=>p[0]==x[1])?x[1]+'.html'+(x[2]||''):`${GH}/blob/main/docs/${x[1]}.md${x[2]||''}`;else if(href.startsWith('../'))href=`${GH}/blob/main/${href.slice(3)}`;return `<a href="${href}">${this.parser.parseInline(tokens)}</a>`},
  table(t){const row=(c,g)=>'<tr>'+c.map(x=>`<${g}>${this.parser.parseInline(x.tokens)}</${g}>`).join('')+'</tr>';return `<div class="table"><table><thead>${row(t.header,'th')}</thead><tbody>${t.rows.map(r=>row(r,'td')).join('')}</tbody></table></div>`}}});
 // What's new is the changelog, without a version that isn't out yet
 const md=f=='whats-new'?fs.readFileSync(`${src}/../CHANGELOG.md`,'utf8').replace(/^# .*/,'# What’s new').split(/^(?=## )/m).filter(x=>!/^## .*not released/.test(x)).join(''):fs.readFileSync(`${src}/${f}.md`,'utf8'),body=keys(m.parse(md)),title=md.match(/^# (.*)/m)[1];
 const side=pages.map(([p,t],i)=>`<li><a href="${p}.html"${i==n?' aria-current="page"':''}>${t}</a>${i==n?'<ul>'+heads.map(([i,h])=>`<li><a href="#${i}">${h}</a></li>`).join('')+'</ul>':''}</li>`).join('')+`<li><a href="${GH}/blob/main/docs/DEVELOPMENT.md">Build it yourself</a></li>`;
 for(const x of body.split(/(?=<h[123] )/)){const h=x.match(/^<h\d id="([^"]*)">(.*?)<\/h\d>/);if(h)index.push([f+'.html#'+h[1],plain(h[2]),name,plain(x.slice(h[0].length))])}
 const next=pages[n+1],prev=pages[n-1];
 fs.writeFileSync(`${out}/docs/${f}.html`,`<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>${title} · Murmur</title><link rel="icon" href="../img/icon.svg"><link rel="stylesheet" href="../base.css"><link rel="stylesheet" href="../docs.css"></head><body>
${nav}
<div class="doc"><details class="side" open><summary>Docs</summary><input type="search" placeholder="Search the docs" aria-label="Search the docs"><ul class="found" hidden></ul><ul class="all">${side}</ul></details>
<main>${body}<div class="turn">${prev?`<a href="${prev[0]}.html"><small>Before</small>${prev[1]}</a>`:'<span></span>'}${next?`<a class="next" href="${next[0]}.html"><small>Next</small>${next[1]}</a>`:''}</div></main></div>
<footer><a href="../index.html">Front page</a><a href="faq.html">FAQ</a><a href="${GH}">GitHub</a><a href="${GH}/blob/main/LICENSE">License</a><p>Murmur is designed, directed and tested by cvou7, and built with Claude, Anthropic's AI. It isn't affiliated with YouTube, SoundCloud or any other service named here.</p></footer>
<script src="search.js"></script></body></html>`)});

fs.writeFileSync(out+'/docs/search.js','const D='+JSON.stringify(index)+`;
{const side=document.querySelector('.side'),q=side.querySelector('input'),found=side.querySelector('.found'),all=side.querySelector('.all');
if(innerWidth<900)side.open=false;
q.oninput=()=>{const w=q.value.toLowerCase().split(/\\s+/).filter(Boolean);found.hidden=!w.length;all.hidden=!!w.length;found.replaceChildren();if(!w.length)return;
 const hits=D.map(([u,h,p,t])=>{const a=h.toLowerCase(),b=(a+' '+p+' '+t).toLowerCase();return w.every(x=>b.includes(x))?[w.filter(x=>a.includes(x)).length,u,h,p]:0}).filter(Boolean).sort((a,b)=>b[0]-a[0]).slice(0,8);
 for(const [,u,h,p] of hits){const li=document.createElement('li'),a=document.createElement('a'),s=document.createElement('small');a.href=u;a.textContent=h;s.textContent=p;a.append(s);li.append(a);found.append(li)}
 if(!hits.length){const li=document.createElement('li');li.className='none';li.textContent='Nothing found';found.append(li)}};
found.onclick=e=>{if(e.target.closest('a')){q.value='';q.oninput();if(innerWidth<900)side.open=false}}}
`);
