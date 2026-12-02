// Starts the web client (cloud.html): says to src/web.rs that this page is
// the cloud client, not the site's demo, keeps this load's errors for
// debugging, and loads the editor (which starts the sync worker).
window.QUIET_CLOUD = true;
window.quietErrors = [];
const err = console.error.bind(console);
console.error = (...a) => { window.quietErrors.push(a.map(String).join(" ").slice(0, 600)); err(...a); };

const status = (t) => { document.getElementById("status").textContent = t; };
if (!("Worker" in window) || !navigator.storage?.getDirectory) status("This browser can't run Quiet. Please use a recent Chrome, Edge, Firefox or Safari.");
else {
  const { default: init } = await import("./quiet_md.js");
  init().catch((e) => { status(`This browser could not start Quiet (${e}).`); console.error(e); });
}
