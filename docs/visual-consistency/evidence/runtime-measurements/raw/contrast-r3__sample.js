(()=>{
const P=s=>{const m=s.match(/rgba?\(([^)]+)\)/);if(!m)return null;const p=m[1].split(/[ ,\/]+/).filter(Boolean).map(Number);return {r:p[0],g:p[1],b:p[2],a:p.length>3?p[3]:1};};
const over=(t,u)=>({r:t.r*t.a+u.r*(1-t.a),g:t.g*t.a+u.g*(1-t.a),b:t.b*t.a+u.b*(1-t.a),a:1});
const lin=c=>{c/=255;return c<=0.04045?c/12.92:Math.pow((c+0.055)/1.055,2.4);};
const L=c=>0.2126*lin(c.r)+0.7152*lin(c.g)+0.0722*lin(c.b);
const ratio=(a,b)=>{const x=L(a),y=L(b);return +((Math.max(x,y)+0.05)/(Math.min(x,y)+0.05)).toFixed(3);};
const chain=el=>{const c=[];let e=el;while(e&&e.nodeType===1){c.unshift(e);e=e.parentElement;}return c;};
const bgOf=(el)=>{let bg={r:255,g:255,b:255,a:1};for(const e of chain(el)){const c=P(getComputedStyle(e).backgroundColor);if(c&&c.a>0)bg=over(c,bg);}return bg;};
const bgExcl=(el)=>{let bg={r:255,g:255,b:255,a:1};for(const e of chain(el.parentElement)){const c=P(getComputedStyle(e).backgroundColor);if(c&&c.a>0)bg=over(c,bg);}return bg;};
const opac=el=>{let o=1;for(const e of chain(el))o*=parseFloat(getComputedStyle(e).opacity);return o;};
const fmt=c=>`rgb(${Math.round(c.r)},${Math.round(c.g)},${Math.round(c.b)})`;
const textEls=sel=>[...document.querySelectorAll(sel)].filter(e=>[...e.childNodes].some(n=>n.nodeType===3&&n.textContent.trim())&&e.getBoundingClientRect().width>0&&e.getBoundingClientRect().height>0);
const sampleText=(name,sel)=>{const els=textEls(sel);return {selector:sel,name,count:els.length,samples:els.slice(0,4).map(el=>{const bg=bgOf(el);const fgRaw=P(getComputedStyle(el).color);const o=opac(el);const a=fgRaw.a*o;const fg=over({r:fgRaw.r,g:fgRaw.g,b:fgRaw.b,a},bg);return {text:[...el.childNodes].filter(n=>n.nodeType===3).map(n=>n.textContent.trim()).join(' ').slice(0,40),cls:String(el.className).slice(0,80),fg:fmt(fg),fgRaw:getComputedStyle(el).color,bg:fmt(bg),opacity:+o.toFixed(3),ratio:ratio(fg,bg),threshold:4.5,pass:ratio(fg,bg)>=4.5,visible:getComputedStyle(el).visibility!=='hidden'};})};};
const sampleBorder=(name,sel)=>{const els=[...document.querySelectorAll(sel)].filter(e=>{const r=e.getBoundingClientRect();return r.width>0&&r.height>0;});return {selector:sel,name,count:els.length,samples:els.slice(0,3).map(el=>{const bc=P(getComputedStyle(el).borderTopColor);const bgp=bgExcl(el);const o=opac(el);const bc2=over({r:bc.r,g:bc.g,b:bc.b,a:bc.a*o},bgp);return {tag:el.tagName,cls:String(el.className).slice(0,80),border:fmt(bc2),borderRaw:getComputedStyle(el).borderTopColor,bgBehind:fmt(bgp),ratio:ratio(bc2,bgp),threshold:3,pass:ratio(bc2,bgp)>=3,placeholder:el.getAttribute('placeholder')||null,hasText:(el.value||'').length>0};})};};
const theme=document.documentElement.getAttribute('data-theme');
return JSON.stringify({theme,url:location.hash,
 muted:sampleText('MUT (text-muted-foreground)','.text-muted-foreground'),
 sidebarPrimary:sampleText('TXT-17 (sidebar-primary)','[class*="bg-sidebar-primary"]'),
 destructiveTint20:sampleText('TNT-destructive-20 (bg-destructive/20 text)','[class*="bg-destructive/20"]'),
 inputBorder:sampleBorder('NTX-INP (border-input)','[class*="border-input"]'),
 focusRing:sampleBorder('NTX-FOC (focus-visible:border-ring)','[class*="focus-visible\\:border-ring"],[class*="border-ring"]')},null,1);
})()
