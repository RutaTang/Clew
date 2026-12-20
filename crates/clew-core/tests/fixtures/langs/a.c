#include <stdio.h>
#include "store.h"

#define RATE 10

struct cart {
    int items;
};

typedef int (*pricer)(const struct cart *);

static int total(const struct cart *c);

static int total(const struct cart *c)
{
    return c->items * RATE;
}

int main(void)
{
    struct cart c = { 1 };
    printf("%d\n", total(&c) + store_open("a"));
    return 0;
}
