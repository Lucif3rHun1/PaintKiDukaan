// Obscura CDP harness (Designer). Navigate, wait, optional pre-action, screenshot, read DOM text.
// unlock:true types the owner PIN from the mode-600 creds file in-process (never printed/stored).
import fs from "node:fs";
const jobs = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
const outDir = process.argv[3], outJson = process.argv[4];
const ws = new WebSocket("ws://127.0.0.1:9333/devtools/browser");
let id = 0; const pend = new Map();
const send = (method, params = {}, sessionId) => new Promise((res, rej) => { const i = ++id; pend.set(i, { res, rej }); ws.send(JSON.stringify({ id: i, method, params, sessionId })); });
ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id && pend.has(m.id)) { const p = pend.get(m.id); pend.delete(m.id); m.error ? p.rej(new Error(JSON.stringify(m.error))) : p.res(m.result); } };
const sleep = (ms) => new Promise(r => setTimeout(r, ms));
const ev = async (sid, expr) => (await send("Runtime.evaluate", { expression: expr, returnByValue: true }, sid)).result?.value;
const LOCKED = "/Enter your PIN/.test(document.body.innerText)";
ws.onopen = async () => {
  const results = [];
  for (const job of jobs) {
    let targetId, sid, info = {};
    try {
      ({ targetId } = await send("Target.createTarget", { url: "about:blank" }));
      ({ sessionId: sid } = await send("Target.attachToTarget", { targetId, flatten: true }));
      await send("Page.enable", {}, sid); await send("Runtime.enable", {}, sid);
      await send("Emulation.setDeviceMetricsOverride", { width: job.w, height: job.h, deviceScaleFactor: 1, mobile: job.w < 768 }, sid);
      if (job.theme) await send("Page.addScriptToEvaluateOnNewDocument", { source: `localStorage.setItem('paintkiduakan.theme','${job.theme}')` }, sid);
      await send("Page.navigate", { url: job.url }, sid);
      await sleep(job.wait ?? 3000);
      if (job.unlock && (await ev(sid, `(${LOCKED})`))) {
        const pin = (fs.readFileSync(process.env.PKB_CREDS, "utf8").match(/^owner_pin=(.*)$/m) || [])[1]?.trim();
        await ev(sid, "(()=>{const i=document.querySelector('input');i&&i.focus();return !!i})()");
        if (pin) await send("Input.insertText", { text: pin }, sid);
        await ev(sid, "(()=>{const b=[...document.querySelectorAll('button')].find(x=>x.textContent.trim()==='Unlock');if(b)b.click();return !!b})()");
        await sleep(job.unlockWait ?? 5000);
        info.unlock = (await ev(sid, `(${LOCKED})`)) ? "still-locked" : "unlocked";
        if (job.url) await send("Page.navigate", { url: job.url }, sid);
        await sleep(job.wait ?? 3000);
      }
      if (job.pre) { info.pre = await ev(sid, job.pre); await sleep(job.postWait ?? 1500); }
      if (job.wheel) { await send("Input.dispatchMouseEvent", { type: "mouseWheel", x: job.wheel.x, y: job.wheel.y, deltaX: 0, deltaY: job.wheel.deltaY }, sid); await sleep(job.wheel.wait ?? 1500); info.wheel = "dispatched deltaY=" + job.wheel.deltaY; }
      if (job.clickSel) { const xy = JSON.parse(await ev(sid, `(()=>{const e=document.querySelector(${JSON.stringify(job.clickSel)});if(!e)return JSON.stringify(null);const r=e.getBoundingClientRect();return JSON.stringify([r.x+r.width/2,r.y+r.height/2])})()`)); if (xy) { await send("Input.dispatchMouseEvent", { type: "mousePressed", x: xy[0], y: xy[1], button: "left", clickCount: 1 }, sid); await send("Input.dispatchMouseEvent", { type: "mouseReleased", x: xy[0], y: xy[1], button: "left", clickCount: 1 }, sid); await sleep(600); info.click = "clicked " + xy.map(Math.round).join(","); } else info.click = "no element"; }
      if (job.keyAfter) { await send("Input.dispatchKeyEvent", { type: "keyDown", key: "Shift", code: "ShiftLeft", windowsVirtualKeyCode: 16 }, sid); await send("Input.dispatchKeyEvent", { type: "keyUp", key: "Shift", code: "ShiftLeft", windowsVirtualKeyCode: 16 }, sid); await sleep(500); info.keyAfter = "Shift sent"; }
      if (job.eval) info.eval = await ev(sid, job.eval);
      info = { ...info, ...(await ev(sid, `(()=>{const t=(document.body.innerText||'').replace(/\\s+/g,' ').trim();return{hash:location.hash,theme:document.documentElement.getAttribute('data-theme'),len:t.length,text:t.slice(0,400),locked:/Enter your PIN/.test(t),sw:document.documentElement.scrollWidth,cw:document.documentElement.clientWidth}})()`)) };
      if (info.locked && !job.allowLocked) { results.push({ name: job.name, error: "LOCKED: capture discarded", ...info }); }
      else {
        const shot = await send("Page.captureScreenshot", { format: "png" }, sid);
        fs.writeFileSync(`${outDir}/${job.name}.png`, Buffer.from(shot.data, "base64"));
        results.push({ name: job.name, file: `${outDir}/${job.name}.png`, ...info });
      }
    } catch (e) { results.push({ name: job.name, error: e.message }); }
    fs.writeFileSync(outJson, JSON.stringify(results, null, 2));
    try { if (targetId) await send("Target.closeTarget", { targetId }); } catch {}
  }
  console.log("done", results.length); ws.close(); process.exit(0);
};
setTimeout(() => { console.log("timeout"); process.exit(1); }, 1500000);
