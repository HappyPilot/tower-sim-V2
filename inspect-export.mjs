import fs from 'node:fs';
import {projectStatic1330} from './src/static-1330.mjs';
if (process.argv.length!==3) { console.error('Usage: node inspect-export.mjs PATH_TO_YOUR_OFFICIAL_EXPORT'); process.exit(2); }
try { const st=fs.statSync(process.argv[2]); if(!st.isFile() || st.size>2*1024*1024) throw Error('Expected a small official JSON export'); console.log(JSON.stringify(projectStatic1330(fs.readFileSync(process.argv[2])),null,2)); } catch(e) { console.error('Export not admitted: '+e.message); process.exit(2); }
