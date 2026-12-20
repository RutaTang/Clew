create table orders (
  id bigint primary key,
  cents integer not null
);

-- What all of them cost.
create view totals as
select sum(cents) as cents from orders;

create function total() returns integer language sql as $$
  select tax(sum(cents)::integer) from orders;
$$;
