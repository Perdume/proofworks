const express = require("express");
const app = express();

app.get("/api/products", async (req, res) => {
  res.set("Cache-Control", "max-age=60, s-maxage=3600");
  res.json(await listProducts());
});

app.get("/api/me", requireLogin, (req, res) => {
  res.set("Cache-Control", "no-cache");
  res.json(req.user);
});

app.get("/account/", requireLogin, (req, res) => {
  res.set("Cache-Control", "private, no-store");
  res.render("account", { user: req.user });
});

app.get("/login", (req, res) => {
  res.set("Cache-Control", "public, max-age=300");
  res.render("login", { csrf: req.csrfToken() });
});

module.exports = app;
