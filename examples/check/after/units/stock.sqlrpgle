**free
/copy 'copies/layouts.rpgleinc'
dcl-s total packed(9:2);
dcl-ds rows likeds(tSku) dim(10);

exec sql declare c1 cursor for select units from stock;
exec sql open c1;
exec sql fetch next from c1 for 10 rows into :rows;
total = rows(1).units;
return;
