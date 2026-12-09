require('dotenv').config();
const express = require('express');
const bodyParser = require('body-parser');
const orders = require('./orders');

const app = express();
app.use(bodyParser.json());
app.use(bodyParser.urlencoded({ extended: true }));

app.get('/orders/:id?', async (req, res) => {
  res.json(req.params.id ? await orders.get(req.params.id) : await orders.list());
});

app.post('/orders', async (req, res) => {
  res.status(201).json(await orders.create(req.body));
});

app.get('/exports/*', (req, res) => {
  res.sendFile(req.params[0], { root: 'exports' });
});

app.listen(process.env.PORT || 3000);
