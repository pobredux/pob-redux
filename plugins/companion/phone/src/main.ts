import "../../../../src/app.css";
import "./phone.css";
import { mount } from "svelte";
import { signIn } from "./api";
import App from "./App.svelte";

// A code scanned into a tab that already shows the page changes only the hash, which does not reload it.
addEventListener("hashchange", () => {
  if (/[#&]t=[0-9a-f]{64}/.test(location.hash)) location.reload();
});

void signIn().finally(() => mount(App, { target: document.getElementById("app")! }));
