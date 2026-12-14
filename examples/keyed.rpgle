**free
/copy LAB/QRPGLESRC,KEYS
dcl-f bins keyed usage(*update);
setll (zone:slot) bins;
dsply %equal(bins);
reade zone bins;
qty += 1;
update binrec;
chain(n) (zone:slot) bins;
dsply qty;
setgt zone bins;
readp bins;
dsply qty;
