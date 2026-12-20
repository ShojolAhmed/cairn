// Run only in the isolated desktop test build. Uses real FileReader and core previews.
const find = (selector) => document.querySelector(selector);
const count = () => document.querySelectorAll(".attachment-chip").length;
const pause = () => new Promise((resolve) => setTimeout(resolve, 40));
async function check(condition, name) {
  for (let i = 0; i < 125; i++) {
    if (condition()) return;
    await pause();
  }
  throw Error(name);
}

const status = document.createElement("button");
status.style.cssText = "position:fixed;top:50px;right:12px;z-index:9999;background:white;color:black;padding:8px";
status.textContent = "Testing file drops…";
document.body.append(status);

async function run() {
  await check(() => find(".composer textarea"), "composer");
  await pause();
  const chat = find(".chat-view");
  const input = find(".composer textarea");
  const note = new File(["Sample notes"], "notes.md", { type: "text/markdown" });
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 32;
  const ctx = canvas.getContext("2d");
  ctx.fillStyle = "#74bfae";
  ctx.fillRect(0, 0, 32, 32);
  const png = new File([await new Promise((resolve) => canvas.toBlob(resolve))],
    "square.png", { type: "image/png" });

  function drag(type, target = chat, files = [note, png]) {
    const dataTransfer = new DataTransfer();
    for (const file of files) dataTransfer.items.add(file);
    if (!files.length) dataTransfer.setData("text/plain", "draft");
    const event = new DragEvent(type, { dataTransfer, bubbles: true, cancelable: true });
    target.dispatchEvent(event);
    return event.defaultPrevented;
  }

  if (drag("dragover", input, [])) throw Error("text drag intercepted");
  if (!drag("drop", document.body)) throw Error("outside navigation");
  await pause();
  if (count()) throw Error("outside drop attached");
  drag("dragenter");
  await check(() => find(".file-drop"), "dragenter");
  drag("dragleave");
  await check(() => !find(".file-drop"), "dragleave");

  // Cancel on the first render of the busy button, before the reader finishes.
  let cancelled = false;
  const cancel = new MutationObserver(() => {
    const button = find('[aria-label="Cancel preview"]');
    if (button) {
      cancelled = true;
      cancel.disconnect();
      button.click();
    }
  });
  cancel.observe(chat, { attributes: true, subtree: true });
  drag("drop", chat, [note, png]);
  await pause();
  await check(() => cancelled && !find('[aria-label="Cancel preview"]'), "cancel");
  if (count()) throw Error("cancelled batch attached");

  drag("drop", input, [note, note, note, note, note]);
  await check(() => find(".toast--error"), "file count");
  find(".toast__close").click();
  await check(() => !find(".toast--error"), "dismiss toast");
  drag("drop", chat, [note, new File(["bad"], "bad.exe")]);
  await check(() => find(".toast--error"), "unsupported type");
  if (count()) throw Error("partial batch");
  find(".toast__close").click();
  await check(() => !find(".toast--error"), "dismiss toast");
  drag("drop", input);
  await check(() => count() === 2, "mixed batch");
  if (find(".attachment-chip pre")?.textContent !== "Sample notes") throw Error("document");
  await check(() => find(".attachment-thumb")?.naturalWidth === 32, "image");

  drag("drop", input, [note, note, note]);
  await check(() => find(".toast--error"), "existing attachments");
  find(".toast__close").click();
  await check(() => !find(".toast--error"), "dismiss toast");
  drag("drop", input, [new File([new Uint8Array(10000001)], "large.txt")]);
  await check(() => find(".toast--error"), "10 MB limit");
  find(".toast__close").click();
  await check(() => !find(".toast--error"), "dismiss toast");
  const big = new File([new Uint8Array(6000000)], "big.txt");
  drag("drop", input, [big, big]);
  await check(() => find(".toast--error"), "combined limit");
  find(".toast__close").click();
  await check(() => !find(".toast--error"), "dismiss toast");
  await pause();
  if (count() !== 2) throw Error("draft retention");

  drag("dragover", input);
  await check(() => find(".file-drop"), "dragover");
  const box = find(".file-drop").getBoundingClientRect();
  const area = chat.getBoundingClientRect();
  if (Math.abs(box.left - area.left - 16) > 1 || Math.abs(box.right - area.right + 16) > 1 ||
      Math.abs(box.top - area.top - 16) > 1 || Math.abs(box.bottom - area.bottom + 16) > 1)
    throw Error("overlay inset");
  status.textContent = "PASS · " + devicePixelRatio + " · Show previews";
  status.onclick = () => {
    drag("dragleave");
    status.remove();
  };
}

run().catch((error) => { status.textContent = "FAIL · " + error.message; });
