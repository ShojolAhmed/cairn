// Load only in an isolated test build. Exercises real inputs, IPC and downloads.
const find = (selector) => document.querySelector(selector);
const button = (label) => [...document.querySelectorAll("button")]
  .find((node) => node.textContent.trim() === label);
async function until(test, step) {
  for (let i = 0; i < 200; i++) {
    if (test()) return;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  throw Error(step);
}
function choose(selector, file) {
  const input = find(selector);
  const transfer = new DataTransfer();
  transfer.items.add(file);
  input.files = transfer.files;
  input.dispatchEvent(new Event("change", { bubbles: true }));
  if (input.value) throw Error("input did not reset");
}

async function run() {
  const picker = '.composer input[type="file"]';
  await until(() => find(picker), "composer");
  const text = "Cairn transfer test";
  choose(picker, new File([text], "note.md", { type: "text/markdown" }));
  await until(() => find(".attachment-chip"), "attachment preview");
  find(".sidebar-settings").click();
  await until(() => button("Data & diagnostics"), "settings");
  button("Data & diagnostics").click();
  const input = '.transfer input[type="file"]';
  await until(() => find(input), "transfer");
  choose(input, new File(["{"], "broken.json"));
  await until(() => find('.transfer [role="alert"]'), "invalid JSON");
  const archive = { version: 1, detail: {
    conversation: { id: "old", title: "QA transfer", archived: false, tags: "",
      pinned: false, messageCount: 1, preview: "", createdAt: "", updatedAt: "" },
    messages: [{ id: "old", conversationId: "old", role: "user", content: "example",
      reasoning: "", status: "complete", createdAt: new Date().toISOString(), updatedAt: "",
      attachments: [{ name: "note.md", mime: "text/markdown", data: btoa(text), text: "wrong" }] }],
  }};
  choose(input, new File([JSON.stringify(archive)], "sample.json"));
  const status = () => find('.transfer [role="status"]')?.textContent;
  await until(() => status()?.includes("Imported QA transfer"), "JSON import");
  // WebView2 can suppress a second automatic download. Run once per format.
  const format = document.querySelector('script[src="/transfer.js"]').dataset.format;
  if (!["JSON", "Markdown"].includes(format)) throw Error("set data-format");
  if (button(format).getAttribute("aria-checked") !== "true") {
    button(format).click();
    await until(() => !status(), "reset format");
  }
  button("Export").click();
  await until(() => status() === "Download requested", format);
}

const result = document.createElement("output");
result.style.cssText = "position:fixed;top:40px;right:8px;z-index:9999;background:white;color:black;padding:8px";
document.body.append(result);
run().then(() => { result.textContent = "Check the download on disk"; })
  .catch((error) => { result.textContent = "FAIL · " + error.message; });
