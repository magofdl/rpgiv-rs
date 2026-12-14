**free
dcl-s minimum int(10) inz(7);
dcl-s label char(1);
exec sql declare choices cursor for
  with eligible as (
    select area, qty from bins where qty between :minimum and 35
  )
  select distinct e.area from eligible e
  where exists (select 1 from bins b where b.area = e.area)
  order by case when e.area = 'B' then 0 else 1 end, e.area;
exec sql open choices;
minimum = 100;
exec sql fetch next from choices into :label;
dow sqlcod = 0;
  dsply label;
  exec sql fetch next from choices into :label;
enddo;
exec sql close choices;
