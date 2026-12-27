import "./lib/tokens.css";
import "./lib/base.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { watchSelection } from "./lib/selection";

watchSelection();

mount(App, { target: document.getElementById("app")! });
