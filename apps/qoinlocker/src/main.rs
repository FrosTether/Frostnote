use qoin_consensus::{parse_hash, Payment};
use qoin_p2p::rpc;
use qoin_primitives::monetary::display;
use qoin_wallet::{address, new, password, restore, save, unlock};
use std::{env, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().collect();
    let v: Vec<_> = a.iter().skip(1).map(String::as_str).collect();
    match v.as_slice(){
 ["resolve",port,name]=>{
 qoin_consensus::name_code(name)?;
 println!("{}",rpc(port.parse()?,&format!("resolve {name}"))?);
 }
 ["register",port,path,name,out]=>{
 qoin_consensus::name_code(name)?;
 let status=rpc(port.parse()?,"status")?;
 let f:Vec<_>=status.split_whitespace().collect();
 if f.len()!=7 || !matches!(f[0],"QTST"|"QDEV"){return Err("unsupported node status".into())}
 let net=parse_hash(f[1])?;
 if (f[0]=="QTST") != (net==qoin_consensus::qtst()){return Err("network mismatch".into())}
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let t=Payment::register_network(&net,parse_hash(f[3])?,&sk,name)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("Mine this signed registration within three blocks");
 println!("{}",hex::encode(address(&sk)?));
 }
 ["backup-name",port,path,name,out]=>{
 let code=qoin_consensus::name_code(name)?;
 let owner=parse_hash(&rpc(port.parse()?,&format!("resolve {name}"))?)?;
 qoin_wallet::backup_named(Path::new(path),Path::new(out),password()?.as_bytes(),owner,code)?;
 println!("Verified {name} {}",hex::encode(owner));
 }
 ["restore-name",src,dst]=>{
 let (owner,name)=qoin_wallet::recover_named(Path::new(src),Path::new(dst),password()?.as_bytes())?;
 println!("{name} {}",hex::encode(owner));
 }
 ["new",path]=>println!("{}",hex::encode(new(Path::new(path),password()?.as_bytes())?)),
 ["address",path]=>println!("{}",hex::encode(address(&unlock(Path::new(path),password()?.as_bytes())?)?)),
 ["restore"|"backup",src,dst]=>println!("{}",hex::encode(restore(Path::new(src),Path::new(dst),password()?.as_bytes())?)),
 [cmd @ ("balance"|"coins"),port,owner]=>println!("{}",rpc(port.parse()?,&format!("{cmd} {owner}"))?),
 ["sign-qtst",path,tip,input,to,amount,fee,out]=>{
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let t=Payment::window(parse_hash(tip)?,&sk,parse_hash(input)?,parse_hash(to)?,amount.parse()?,fee.parse()?)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("QTST only. Spend valid for three blocks following {tip}");
 println!("{}",hex::encode(t.id(&qoin_consensus::qtst())));
 }
 ["sign",path,net,input,to,amount,fee,out]=>{
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let net=parse_hash(net)?;
 let t=Payment::issue(&net,&sk,parse_hash(input)?,parse_hash(to)?,amount.parse()?,fee.parse()?)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("QDEV offline signature for {} plus fee {}",display(t.amount),display(t.fee));
 println!("{}",hex::encode(t.id(&net)));
 }
 _=>return Err("qoinlocker register PORT WALLET NAME TX | resolve PORT NAME | backup-name PORT WALLET NAME BUNDLE | restore-name BUNDLE NEW_WALLET | new FILE | address FILE | backup/restore FROM TO | balance/coins PORT LOCK | sign-qtst FILE TIP INPUT LOCK ATOMS FEE OUT | sign FILE NETWORK INPUT LOCK ATOMS FEE OUT".into())
 }
    Ok(())
}
