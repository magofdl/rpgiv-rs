**free
dcl-ds model extname('BINS') qualified template;
end-ds;
dcl-ds item likeds(model);
dcl-pr change extpgm('ADJUST');
  zone char(1) const;
  amount packed(5);
end-pr;
exec sql declare scan cursor for select area, qty from bins;
exec sql open scan;
exec sql fetch scan into :item.area, :item.qty;
dow sqlcode = 0;
  change(item.area : item.qty);
  dsply item.qty;
  exec sql fetch scan into :item.area, :item.qty;
enddo;
dsply sqlcode;
exec sql close scan;
