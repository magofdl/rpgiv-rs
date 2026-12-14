**free
ctl-opt nomain;
/include LAB/SRC,API
dcl-proc bump export;
  dcl-pi *n;
    data likeds(packet);
  end-pi;
  data.first.n += 1;
end-proc;
dcl-proc total export;
  dcl-pi *n int(10);
    data likeds(packet) const;
  end-pi;
  return data.first.n * 2;
end-proc;
dcl-proc valid export;
  dcl-pi *n ind;
    data likeds(packet) value;
  end-pi;
  bump(data);
  return data.first.n=8;
end-proc;
