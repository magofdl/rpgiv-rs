**free
/copy 'copies/layouts.rpgleinc'
dcl-s total packed(9:2);
dcl-ds rows qualified;
  units packed(9:2);
end-ds;

exec sql declare c1 cursor for select units from stock;
exec sql open c1;
exec sql fetch next from c1 for 10 rows into :rows;
total = tSku.units;
return;
