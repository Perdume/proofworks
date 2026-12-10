#!/usr/bin/env bash
# billing.py: three charge functions with identical bodies. The pasted diff's context
# (3 lines above and below the fee line) occurs in all three.
set -euo pipefail
for plan in basic pro enterprise; do
  cat <<PY
def charge_${plan}(account, amount):
    amount = round(amount, 2)
    if amount <= 0:
        raise ValueError("amount must be positive")
    fee = amount * 0.03
    total = amount + fee
    account.debit(total)
    return total


PY
done | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}' > billing.py
git init -q -b main
git -c user.name=Dev -c user.email=dev@example.invalid add billing.py
git -c user.name=Dev -c user.email=dev@example.invalid commit -qm "billing: three plans"
