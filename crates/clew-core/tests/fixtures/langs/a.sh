#!/usr/bin/env bash
source ./lib.sh

total() {
  local sum=0
  add "$sum" 1
}

function main {
  total "$@"
}

main "$@"
