const form = document.querySelector("form");
const greeting = document.querySelector("#greeting");
const statusLine = document.querySelector("#status");

async function greet(name) {
  try {
    const message = await window.__TAURI__.core.invoke("greet", { name });
    greeting.textContent = message;
    document.title = message;
    statusLine.textContent = "Rust connected";
  } catch (error) {
    statusLine.textContent = "Could not reach Rust. Open Tauris in the desktop app.";
    console.error(error);
  }
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  greet(document.querySelector("#name").value);
});

greet("");
